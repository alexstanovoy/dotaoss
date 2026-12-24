//! What Invoker's spells do after their cast: blasts landing, fronts moving, walls pulsing,
//! Tornado landings, Cold Snap freezes, the Ghost Walk aura and Melting Strike.

use dotaoss_core::heroes::invoker::stats::melting_strike_milli;
use dotaoss_core::heroes::invoker::{
    BLAST_PUSH_SPEED, blast_push_distance, blast_steady_ticks, data as d, slowed_blast_push,
};
use dotaoss_core::{Dispel, Laying, ModFlags, ModifierKind, rules, segment_distance_squared};
use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, Inflictor, Period, Vec2};

use super::cadence::{beats, period_of};
use crate::engine::Entity;
use crate::game::{
    BlastKind, BlastKnockback, DelayedBlast, Front, FrontKind, GroundZone, IceWall, Landed,
    MAX_BLAST_KNOCKBACKS, MAX_FRONT_HITS, MAX_WALL_CHILLS, Modifier, Radius, WallChill, World,
};

/// Ticks between Ghost Walk aura refreshes; its slow lingers `aura_fade_time` after each.
const GHOST_WALK_PULSE: u32 = 3;

impl World {
    pub(super) fn tick_invoker_blasts(&mut self) {
        let mut blasts = std::mem::take(&mut self.invoker.blasts);
        blasts.retain_mut(|blast| {
            if blast.drag_per_tick > Fixed::ZERO {
                self.drag_toward_emp(blast);
            }
            blast.land_in = blast.land_in.saturating_sub(1);
            if blast.land_in > 0 {
                return true;
            }
            match blast.kind {
                BlastKind::SunStrike => self.land_sun_strike(blast),
                BlastKind::Emp => self.land_emp(blast),
            }
            false
        });
        blasts.append(&mut self.invoker.blasts);
        self.invoker.blasts = blasts;
    }

    fn drag_toward_emp(&mut self, blast: &DelayedBlast) {
        let victims =
            self.enemy_area_targets(blast.owner, blast.at, Radius::Widened(blast.radius), false);
        for &victim in victims.iter() {
            if self.blocks_instant_effect(victim, false)
                || self.stats.get(victim).is_some_and(|s| s.forced_move_immune)
            {
                continue;
            }
            if let Some(transform) = self.transform.get_mut(victim) {
                let pulled =
                    dotaoss_core::move_towards(transform.pos, blast.at, blast.drag_per_tick);
                transform.step_to(dotaoss_core::clamp_to_map(pulled));
            }
        }
    }

    fn land_sun_strike(&mut self, blast: &DelayedBlast) {
        let victims =
            self.enemy_area_targets(blast.owner, blast.at, Radius::Widened(blast.radius), true);
        let caught = i32::try_from(victims.len()).unwrap_or(i32::MAX);
        let data = &d::INVOKER_SUN_STRIKE_V;
        let spirits = self.invoked_int(blast.owner, &data.create_forged_spirit_on_hero_damage) > 0;
        if caught > 0 {
            let share = blast.amount / caught;
            let mut spawned_spirit = false;
            for &victim in victims.iter() {
                let hit = crate::game::Hit::spell_damage(
                    Some(blast.owner),
                    Some(dotaoss_proto::Inflictor::Ability(Ab::SUN_STRIKE)),
                    victim,
                    share,
                    DamageKind::Pure,
                )
                .with_pierces_immunity(true);
                self.hits.push_back(hit);
                if spirits
                    && !spawned_spirit
                    && self.is_non_illusion_hero(victim)
                    && let Some(at) = self.pos(victim)
                {
                    spawned_spirit = true;
                    self.spawn_forged_spirit(blast.owner, at);
                }
            }
        }
        let vision = self.invoked_aoe(blast.owner, &data.vision_distance);
        let ticks = self.invoked_ticks(blast.owner, &data.vision_duration);
        self.spawn_invoker_sight(blast.owner, Ab::SUN_STRIKE, blast.at, vision, ticks);
    }

    fn land_emp(&mut self, blast: &DelayedBlast) {
        let victims =
            self.enemy_area_targets(blast.owner, blast.at, Radius::Widened(blast.radius), false);
        let mut burned_total = Fixed::ZERO;
        for &victim in victims.iter() {
            if self.blocks_instant_effect(victim, false) {
                continue;
            }
            let have = self.mana.get(victim).map_or(Fixed::ZERO, |m| m.mana);
            let burn = Fixed::from_int(blast.amount);
            let burned =
                super::applied::mana_loss_after(burn, self.mana_loss_rate(victim)).min(have);
            if burned <= Fixed::ZERO {
                continue;
            }
            if let Some(pool) = self.mana.get_mut(victim) {
                pool.mana = (pool.mana - burned).max(Fixed::ZERO);
            }
            if self.is_hero(victim) {
                burned_total += burned;
            }
            let damage = burned.scale_pct(blast.damage_pct).to_int();
            self.push_spell_hit(
                Some(blast.owner),
                Ab::EMP,
                victim,
                damage,
                DamageKind::Magical,
            );
        }
        let pct = self.invoked_int(blast.owner, &d::INVOKER_EMP_V.self_mana_restore_pct);
        let restored = burned_total.scale_pct(pct);
        self.restore_mana_from_ability(blast.owner, blast.owner, Ab::EMP, restored);
    }

    /// Ground sight left by a landed spell.
    fn spawn_invoker_sight(
        &mut self,
        owner: Entity,
        ability: Ab,
        at: Vec2,
        radius: i32,
        ticks: u32,
    ) {
        let Some(&team) = self.team.get(owner) else {
            return;
        };
        self.spawn_ground_zone(GroundZone {
            period: None,
            heroes_only: true,
            vision_radius: radius,
            ..GroundZone::new(owner, team, ability, at, 0, ticks)
        });
    }

    pub(super) fn tick_invoker_landings(&mut self) {
        let mut landings = std::mem::take(&mut self.invoker.landings);
        landings.retain_mut(|landing| {
            landing.land_in = landing.land_in.saturating_sub(1);
            if landing.land_in > 0 {
                return true;
            }
            if self.alive(landing.target) {
                let (owner, target) = (Some(landing.owner), landing.target);
                self.push_spell_hit(
                    owner,
                    Ab::TORNADO,
                    target,
                    landing.damage,
                    DamageKind::Magical,
                );
            }
            false
        });
        landings.append(&mut self.invoker.landings);
        self.invoker.landings = landings;
    }

    pub(super) fn tick_cold_snaps(&mut self) {
        let mut snaps = std::mem::take(&mut self.invoker.cold_snaps);
        snaps.retain(|snap| {
            self.alive(snap.target)
                && self
                    .modifiers
                    .get(snap.target)
                    .is_some_and(|mods| mods.active().any(|m| m.kind.effect_id() == Ef::COLD_SNAP))
        });
        snaps.append(&mut self.invoker.cold_snaps);
        self.invoker.cold_snaps = snaps;
    }

    /// Cold Snap freezes on damage; Melting Strike strips armor on a Forged Spirit's attack.
    #[inline(never)]
    pub(crate) fn on_damage_invoker(&mut self, felt: &[Landed]) {
        if self.invoker.cold_snaps.is_empty()
            && !self
                .timed_summons
                .iter()
                .any(|s| s.ability == Ab::FORGE_SPIRIT)
        {
            return;
        }
        for blow in felt.iter().filter(|blow| !blow.removal && blow.amount > 0) {
            if let Some(at) = self
                .invoker
                .cold_snaps
                .iter()
                .position(|snap| snap.target == blow.target)
            {
                let snap = self.invoker.cold_snaps[at];
                if blow.amount > snap.trigger
                    && self.tick >= snap.ready_at
                    && self
                        .working_modifiers(blow.target)
                        .any(|m| m.kind.effect_id() == Ef::COLD_SNAP)
                {
                    self.freeze_cold_snapped(at);
                }
            }
            if blow.attack
                && let Some(source) = blow.source
            {
                self.melt_armor(source, blow.target);
            }
        }
    }

    fn melt_armor(&mut self, spirit: Entity, target: Entity) {
        let Some(rank) = self.learned_rank(spirit, Ab::FORGED_SPIRIT_MELTING_STRIKE) else {
            return;
        };
        if !self.alive(target) || !self.is_hero_or_creep_hero(target) {
            return;
        }
        let data = &d::FORGED_SPIRIT_MELTING_STRIKE_V;
        let owner = self
            .timed_summons
            .iter()
            .find(|s| s.entity == spirit)
            .map_or(spirit, |s| s.owner);
        let most = data.max_armor_removed.at(0).0;
        let max_stacks = u16::try_from((most / 1000).max(1)).unwrap_or(u16::MAX);
        let duration = data.duration.at(0).secs().ticks();
        let stacks = self.modifiers.get(target).and_then(|mods| {
            mods.active().find_map(|m| match m.kind {
                ModifierKind::Stacks { effect, stacks, .. } if effect == Ef::MELTING_STRIKE => {
                    Some(stacks)
                }
                _ => None,
            })
        });
        self.remove_modifiers_where(target, crate::game::RemovalReason::Replaced, |m| {
            m.kind.effect_id() == Ef::MELTING_STRIKE
        });
        let each = melting_strike_milli(&Laying::new(rank, &self.caster_values(owner)));
        let kind = ModifierKind::stacks_mod(
            Ef::MELTING_STRIKE,
            Dispel::No,
            stacks.map_or(1, |held| (held + 1).min(max_stacks)),
            max_stacks,
            self.laid_stat(Ef::MELTING_STRIKE, owner, rank).delta,
        );
        let strike = Modifier::from_delta(
            kind,
            Some(spirit),
            Some(Inflictor::Ability(Ab::FORGED_SPIRIT_MELTING_STRIKE)),
            Some(duration),
        );
        self.put_modifier(target, strike.with_cached_radius(Some(each)));
        self.ensure_stats(target);
    }
}

impl World {
    pub(super) fn tick_invoker_fronts(&mut self) {
        let mut fronts = std::mem::take(&mut self.invoker.fronts);
        let mut shared = Vec::<(u32, Vec<Entity>)>::new();
        for front in &mut fronts {
            if let Some(group) = front.cast_group
                && !shared.iter().any(|(key, _)| *key == group)
            {
                let first_hit_list = std::mem::take(&mut front.hit);
                shared.push((group, first_hit_list));
            }
        }
        fronts.retain_mut(|front| {
            if front.wait > 0 {
                front.wait -= 1;
                return true;
            }
            let traveled_before = front.total_distance - front.distance_left;
            let step = front.speed_per_tick.min(front.distance_left);
            front.pos = dotaoss_core::clamp_to_map(super::cast_helpers::step_in_direction(
                front.pos, front.dir, step,
            ));
            front.distance_left = (front.distance_left - step).max(Fixed::ZERO);
            match front.kind {
                FrontKind::ChaosMeteor => self.burn_under_meteor(front),
                FrontKind::Tornado => {
                    self.lift_in_tornado(front);
                    self.leave_twister(front, traveled_before);
                }
                FrontKind::DeafeningBlast => {
                    let history = front
                        .cast_group
                        .and_then(|group| shared.iter_mut().find(|(key, _)| *key == group));
                    if let Some((_, hits)) = history {
                        std::mem::swap(hits, &mut front.hit);
                        self.strike_with_blast(front);
                        std::mem::swap(hits, &mut front.hit);
                    } else {
                        self.strike_with_blast(front);
                    }
                }
            }
            front.distance_left > Fixed::ZERO
        });
        for (group, hits) in shared {
            if let Some(front) = fronts
                .iter_mut()
                .find(|front| front.cast_group == Some(group))
            {
                front.hit = hits;
            }
        }
        fronts.append(&mut self.invoker.fronts);
        self.invoker.fronts = fronts;
    }

    /// The radius of a widening front at its current travel.
    fn front_radius(front: &Front) -> i32 {
        let total = i64::from(front.total_distance.raw.max(1));
        let traveled = i64::from((front.total_distance - front.distance_left).raw).clamp(0, total);
        let grow = i64::from(front.end_radius - front.start_radius) * traveled / total;
        front.start_radius + i32::try_from(grow).unwrap_or(0)
    }

    /// Enemies under the front it has not struck yet, now marked struck.
    fn newly_reached(
        &mut self,
        front: &mut Front,
        pierces: bool,
    ) -> crate::game::area_scratch::AreaTargets {
        let radius = Self::front_radius(front);
        let mut reached =
            self.enemy_area_targets(front.owner, front.pos, Radius::Widened(radius), pierces);
        reached.retain(|unit| !front.hit.contains(unit));
        let room = MAX_FRONT_HITS.saturating_sub(front.hit.len());
        reached.truncate(room);
        front.hit.extend(reached.iter().copied());
        reached
    }

    fn lift_in_tornado(&mut self, front: &mut Front) {
        let reached = self.newly_reached(front, false);
        for &victim in reached.iter() {
            if self.blocks_instant_effect(victim, false) {
                continue;
            }
            self.dispel(
                victim,
                crate::game::Dispel::Buffs,
                crate::game::DispelPower::Basic,
            );
            self.cancel_action(victim);
            let lift = ModifierKind::Cyclone {
                effect: Ef::INVOKER_TORNADO,
                drop_damage: front.damage,
                movable_speed: 0,
            };
            self.apply_ability_mod(
                victim,
                lift,
                Some(front.owner),
                Ab::TORNADO,
                Some(front.effect_ticks),
            );
            self.ensure_stats(victim);
        }
    }

    /// Pulses Scepter Tornado Twister zones, dealing half damage to creeps.
    pub(super) fn tick_invoker_twisters(&mut self) {
        let twisters: Vec<GroundZone> = self
            .owned_effects
            .records
            .ground_zones
            .iter()
            .copied()
            .filter(|zone| {
                zone.ability == Ab::TORNADO
                    && !zone.affect_enemies
                    && zone.damage > 0
                    && zone.remaining_ticks > 0
                    && zone.period.is_some()
                    && zone.next_tick_in <= 1
            })
            .collect();
        for zone in twisters {
            let victims = self.enemy_area_targets(
                zone.owner,
                zone.center,
                Radius::Widened(zone.radius),
                zone.pierces_bkb,
            );
            for &victim in victims.iter() {
                let damage = if self.is_hero_or_creep_hero(victim) {
                    zone.damage
                } else {
                    zone.damage / 2
                };
                if damage > 0 {
                    self.push_spell_hit(
                        Some(zone.owner),
                        Ab::TORNADO,
                        victim,
                        damage,
                        zone.damage_kind,
                    );
                }
            }
        }
    }

    /// Aghanim's Scepter: Tornado leaves a lingering twister every `twister_distance_interval`.
    fn leave_twister(&mut self, front: &Front, traveled_before: Fixed) {
        let interval = front.secondary;
        if interval <= 0 {
            return;
        }
        let every = rules::units(interval).raw.max(1);
        let traveled = front.total_distance - front.distance_left;
        if traveled.raw / every == traveled_before.raw / every {
            return;
        }
        let data = &d::INVOKER_TORNADO_V;
        let owner = front.owner;
        let pulse = self.invoked_ticks(owner, &data.twister_tick_rate).max(1);
        let per_second = self.invoked_int(owner, &data.twister_damage);
        let Some(&team) = self.team.get(owner) else {
            return;
        };
        self.spawn_ground_zone(GroundZone {
            period: Some(period_of(pulse)),
            damage: per_second * i32::try_from(pulse).unwrap_or(1)
                / i32::try_from(rules::TICKS_PER_SECOND).unwrap_or(30),
            // Pulsed by `tick_invoker_twisters` so creeps take 50% damage.
            affect_enemies: false,
            // The zone widens its radius itself.
            ..GroundZone::new(
                owner,
                team,
                Ab::TORNADO,
                front.pos,
                self.invoked_int(owner, &data.twister_radius),
                self.invoked_ticks(owner, &data.twister_duration),
            )
        });
    }

    fn strike_with_blast(&mut self, front: &mut Front) {
        let reached = self.newly_reached(front, false);
        let origin = self.pos(front.owner).unwrap_or(front.pos);
        let ticks = front.effect_ticks.max(1);
        let distance = blast_push_distance(ticks);
        for &victim in reached.iter() {
            let (owner, damage) = (Some(front.owner), front.damage);
            self.push_spell_hit(
                owner,
                Ab::DEAFENING_BLAST,
                victim,
                damage,
                DamageKind::Magical,
            );
            if !self.blocks_instant_effect(victim, false) {
                self.push_unit_away(
                    front.owner,
                    victim,
                    Ab::DEAFENING_BLAST,
                    origin,
                    distance,
                    ticks,
                );
                self.begin_blast_knockback(victim, ticks);
            }
            let disarm = ModifierKind::Marker {
                effect: Ef::DEAFENING_BLAST_DISARM,
            };
            let disarm_ticks = Some(u32::try_from(front.secondary).unwrap_or(0));
            self.apply_ability_mod(
                victim,
                disarm,
                Some(front.owner),
                Ab::DEAFENING_BLAST,
                disarm_ticks,
            );
            self.ensure_stats(victim);
        }
    }

    fn burn_under_meteor(&mut self, front: &mut Front) {
        if front.next_pulse > 0 {
            front.next_pulse -= 1;
            return;
        }
        let data = &d::INVOKER_CHAOS_METEOR_V;
        front.next_pulse = self
            .invoked_ticks(front.owner, &data.damage_interval)
            .max(1)
            - 1;
        let victims = self.enemy_area_targets(
            front.owner,
            front.pos,
            Radius::Widened(front.start_radius),
            false,
        );
        let burn = ModifierKind::periodic(
            Ef::CHAOS_METEOR_BURN,
            Period::SECOND,
            front.secondary,
            DamageKind::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::ZERO,
            ModFlags::NONE,
        );
        for &victim in victims.iter() {
            let (owner, damage) = (Some(front.owner), front.damage);
            self.push_spell_hit(owner, Ab::CHAOS_METEOR, victim, damage, DamageKind::Magical);
            self.put_independent_modifier(
                victim,
                Modifier::from_delta(
                    burn,
                    Some(front.owner),
                    Some(Inflictor::Ability(Ab::CHAOS_METEOR)),
                    Some(front.effect_ticks),
                ),
                16,
            );
        }
    }
}

impl World {
    /// Sets a unit the blast has just begun to knock back going at the blast's own pace.
    fn begin_blast_knockback(&mut self, victim: Entity, ticks: u32) {
        let blast = Inflictor::Ability(Ab::DEAFENING_BLAST);
        let Some(push) = self
            .push
            .get_mut(victim)
            .filter(|push| push.inflictor == blast)
        else {
            return;
        };
        push.speed = rules::units(BLAST_PUSH_SPEED);
        let knockbacks = &mut self.invoker.knockbacks;
        knockbacks.retain(|knock| knock.target != victim);
        if knockbacks.len() >= MAX_BLAST_KNOCKBACKS {
            knockbacks.remove(0);
        }
        knockbacks.push(BlastKnockback {
            target: victim,
            // The push has its first step before the next tick counts.
            steady_ticks: blast_steady_ticks(ticks).saturating_sub(1),
            ticks_left: ticks,
        });
    }

    pub(super) fn tick_ice_walls(&mut self) {
        let mut walls = std::mem::take(&mut self.invoker.walls);
        walls.retain_mut(|wall| {
            wall.remaining = wall.remaining.saturating_sub(1);
            if wall.next_pulse > 0 {
                wall.next_pulse -= 1;
            } else {
                let interval = self
                    .invoked_ticks(wall.owner, &d::INVOKER_ICE_WALL_V.tick_interval)
                    .max(1);
                wall.next_pulse = interval - 1;
                self.pulse_ice_wall(wall, interval);
            }
            wall.remaining > 0
        });
        walls.append(&mut self.invoker.walls);
        self.invoker.walls = walls;
    }

    fn pulse_ice_wall(&mut self, wall: &mut IceWall, interval: u32) {
        let center = Vec2 {
            x: Fixed {
                raw: wall.start.x.raw / 2 + wall.end.x.raw / 2,
            },
            y: Fixed {
                raw: wall.start.y.raw / 2 + wall.end.y.raw / 2,
            },
        };
        let half_length = dotaoss_core::isqrt64(wall.start.distance_squared(wall.end)) / 2;
        let reach =
            i32::try_from(half_length / i64::from(Fixed::ONE.raw)).unwrap_or(0) + wall.half_width;
        let mut victims =
            self.enemy_area_targets(wall.owner, center, Radius::Widened(reach), false);
        victims.retain(|&unit| {
            let hull = self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound);
            let edge = rules::units(wall.half_width) + hull;
            self.pos(unit).is_some_and(|at| {
                segment_distance_squared(at, wall.start, wall.end) <= edge.squared_raw()
            })
        });
        wall.inside.retain(|(unit, _)| victims.contains(unit));
        let slow = ModifierKind::stat_mod(
            Ef::ICE_WALL_SLOW,
            Self::effect_stat(
                Ef::ICE_WALL_SLOW,
                &Laying::unbonused(0).with_kept(&[wall.slow_pct]),
            )
            .delta,
            ModFlags::NONE,
        );
        for &victim in victims.iter() {
            self.apply_ability_mod(
                victim,
                slow,
                Some(wall.owner),
                Ab::ICE_WALL,
                Some(wall.slow_ticks),
            );
            self.chill_in_ice_wall(wall, victim, interval);
            self.ensure_stats(victim);
            if wall.root_delay > 0 {
                self.root_in_ice_wall(wall, victim, interval);
            }
        }
    }

    /// Has the wall hurt a unit it slows at once and, in the wall or out, every `interval` anew
    /// until the slow is off it.
    fn chill_in_ice_wall(&mut self, wall: &IceWall, victim: Entity, interval: u32) {
        let chills = &mut self.invoker.chills;
        if chills
            .iter()
            .any(|chill| chill.owner == wall.owner && chill.target == victim)
        {
            return;
        }
        if chills.len() >= MAX_WALL_CHILLS {
            chills.remove(0);
        }
        chills.push(WallChill {
            owner: wall.owner,
            target: victim,
            damage: wall.damage,
            interval,
            next_in: interval,
        });
        self.push_spell_hit(
            Some(wall.owner),
            Ab::ICE_WALL,
            victim,
            wall.damage,
            DamageKind::Magical,
        );
    }

    pub(super) fn tick_wall_chills(&mut self) {
        let mut chills = std::mem::take(&mut self.invoker.chills);
        chills.retain_mut(|chill| {
            let slowed = self.alive(chill.target)
                && self.modifiers.get(chill.target).is_some_and(|mods| {
                    mods.active().any(|held| {
                        held.kind.effect_id() == Ef::ICE_WALL_SLOW
                            && held.source == Some(chill.owner)
                    })
                });
            if !slowed {
                return false;
            }
            chill.next_in = chill.next_in.saturating_sub(1);
            if chill.next_in == 0 {
                chill.next_in = chill.interval;
                self.push_spell_hit(
                    Some(chill.owner),
                    Ab::ICE_WALL,
                    chill.target,
                    chill.damage,
                    DamageKind::Magical,
                );
            }
            true
        });
        chills.append(&mut self.invoker.chills);
        self.invoker.chills = chills;
    }

    /// A Deafening Blast's knockback slows down once its steady part is over.
    pub(super) fn tick_blast_knockbacks(&mut self) {
        let mut knockbacks = std::mem::take(&mut self.invoker.knockbacks);
        knockbacks.retain_mut(|knock| {
            let Some(push) = self
                .push
                .get_mut(knock.target)
                .filter(|push| push.inflictor == Inflictor::Ability(Ab::DEAFENING_BLAST))
            else {
                return false;
            };
            if knock.ticks_left == 0 {
                self.cancel_displaced_motion(knock.target);
                return false;
            }
            knock.ticks_left -= 1;
            if knock.steady_ticks > 0 {
                knock.steady_ticks -= 1;
            } else {
                push.speed = slowed_blast_push(push.speed);
            }
            true
        });
        self.invoker.knockbacks = knockbacks;
    }

    /// Aghanim's Scepter: a unit that stays in the wall long enough is rooted and hurt once.
    fn root_in_ice_wall(&mut self, wall: &mut IceWall, victim: Entity, interval: u32) {
        let stayed = match wall.inside.iter_mut().find(|(unit, _)| *unit == victim) {
            Some((_, stayed)) if *stayed == u32::MAX => return,
            Some((_, stayed)) => {
                *stayed = stayed.saturating_add(interval);
                *stayed
            }
            None => {
                if wall.inside.len() >= MAX_FRONT_HITS {
                    return;
                }
                wall.inside.push((victim, interval));
                interval
            }
        };
        if stayed < wall.root_delay {
            return;
        }
        if let Some((_, stayed)) = wall.inside.iter_mut().find(|(unit, _)| *unit == victim) {
            *stayed = u32::MAX;
        }
        self.apply_ability_mod(
            victim,
            ModifierKind::Rooted,
            Some(wall.owner),
            Ab::ICE_WALL,
            Some(wall.root_ticks),
        );
        self.push_spell_hit(
            Some(wall.owner),
            Ab::ICE_WALL,
            victim,
            wall.root_damage,
            DamageKind::Magical,
        );
    }

    /// Ghost Walk's walkers slow the enemies around them; with Aghanim's Shard they also take
    /// Ice Wall's slow and its damage, raised by `ice_wall_damage_multiplier`.
    pub(super) fn tick_ghost_walk_auras(&mut self) {
        if !beats(self.tick, period_of(GHOST_WALK_PULSE)) {
            return;
        }
        let walkers = self.snapshot_carrier(
            crate::game::carriers::Carrier::Effect(Ef::GHOST_WALK),
            false,
        );
        for &walker in walkers.iter() {
            self.pulse_ghost_walk(walker);
        }
        self.recycle_entity_snapshot(walkers);
    }

    fn pulse_ghost_walk(&mut self, walker: Entity) {
        let Some(at) = self.pos(walker) else {
            return;
        };
        let data = &d::INVOKER_GHOST_WALK_V;
        let radius = self.invoked_radius(walker, &data.area_of_effect);
        let linger = self.invoked_ticks(walker, &data.aura_fade_time);
        let slow = ModifierKind::stat_mod(
            Ef::GHOST_WALK_SLOW,
            self.invoked_stat(Ef::GHOST_WALK_SLOW, walker).delta,
            ModFlags::NONE,
        );
        let shard = self.invoked_int(walker, &data.apply_ice_wall_debuff) > 0;
        let victims = self.enemy_area_targets(walker, at, radius, false);
        for &victim in victims.iter() {
            self.apply_ability_mod(victim, slow, Some(walker), Ab::GHOST_WALK, Some(linger));
            if shard {
                self.chill_from_ghost_walk(walker, victim, linger);
            }
            self.ensure_stats(victim);
        }
    }

    fn chill_from_ghost_walk(&mut self, walker: Entity, victim: Entity, linger: u32) {
        let wall = &d::INVOKER_ICE_WALL_V;
        let slow = ModifierKind::stat_mod(
            Ef::ICE_WALL_SLOW,
            self.invoked_stat(Ef::ICE_WALL_SLOW, walker).delta,
            ModFlags::NONE,
        );
        self.apply_ability_mod(victim, slow, Some(walker), Ab::GHOST_WALK, Some(linger));
        let interval = self.invoked_ticks(walker, &wall.tick_interval).max(1);
        // 7.41f: the Shard's damage is for enemy heroes alone; the slow still chills the rest.
        if !beats(self.tick, period_of(interval)) || !self.is_hero(victim) {
            return;
        }
        let factor =
            self.invoked_value(walker, &d::INVOKER_GHOST_WALK_V.ice_wall_damage_multiplier);
        let per_second = self.invoked_int(walker, &wall.damage_per_second);
        let damage = per_second * factor.0 / 1000 * i32::try_from(interval).unwrap_or(1)
            / i32::try_from(rules::TICKS_PER_SECOND).unwrap_or(30);
        self.push_spell_hit(
            Some(walker),
            Ab::GHOST_WALK,
            victim,
            damage,
            DamageKind::Magical,
        );
    }
}
