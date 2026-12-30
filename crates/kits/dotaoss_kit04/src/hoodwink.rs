use dotaoss_core::heroes::hoodwink::data::{
    HOODWINK_ACORN_SHOT_V, HOODWINK_BUSHWHACK_V, HOODWINK_DECOY_V, HOODWINK_HUNTERS_BOOMERANG_V,
    HOODWINK_MISTWOODS_WAYFARER_V, HOODWINK_SCURRY_V, HOODWINK_SHARPSHOOTER_V,
};
use dotaoss_core::heroes::hoodwink::{BUSHWHACK_PULL_SPEED, BUSHWHACK_STANDOFF};
use dotaoss_core::{
    Buff, ItemPotency, ModFlags, ModifierKind as Mk, Stat, StatDelta, clamp_to_map,
    degrees_to_brads, facing_towards, isqrt64, move_towards, per_tick, percent_to_bp, point_ahead,
    point_along, rules, turn_towards,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::period_of;
use dotaoss_sim::game::systems::cast_helpers::dist_units;
use dotaoss_sim::game::systems::ground_wave::unit_dir_milli;
use dotaoss_sim::game::systems::hoodwink::{
    ACORN_TREE_DURATION_TICKS, AcornProj, BoomerangProj, BushwhackNet, BushwhackTrap, DecoyEntry,
    MAX_ACORNS, MAX_BOLTS, MAX_BOOMERANGS, MAX_DECOYS, MAX_NETS, MAX_RECOILS, MAX_SHARPSHOOTERS,
    MAX_TRAPS, SharpshooterBolt, SharpshooterCharge, SharpshooterRecoil, quad_bezier,
};
use dotaoss_sim::game::systems::illusion::{IllusionLifetime, IllusionSpec};
use dotaoss_sim::game::systems::modifiers::{ApplyCtx, BkbRule, SrRule};
use dotaoss_sim::game::{
    CastCx, CastResult, Hit, InstantAttackSpec, Landed, Missed, Modifier, Purpose, RemovalReason,
    Transform, UnitOrder, WENT_OFF, World, push_bounded, retain_state, wire_id,
};

#[dotaoss_derive::kit(HoodwinkKit)]
impl World {
    /// Mistwoods Wayfarer's redirect chance in percent. The data's
    /// `hero_levelup` bonus already adds one percent a hero level.
    pub fn mistwoods_redirect_chance(&self, victim: Entity) -> u32 {
        self.lv_int(victim, &HOODWINK_MISTWOODS_WAYFARER_V.redirect_chance, 0)
            .clamp(0, 100) as u32
    }

    /// Innate — Mistwoods Wayfarer: deterministically redirects enemy attacks onto nearby trees
    /// when the defender owns `HOODWINK_MISTWOODS_WAYFARER` (not broken, not illusion).
    pub fn filter_mistwoods_wayfarer_hits(&mut self) {
        if self.hits.is_empty() {
            return;
        }
        let mut i = 0;
        let mut roll_idx = 0u32;
        while i < self.hits.len() {
            let hit = self.hits[i];
            if !hit.attack {
                i += 1;
                continue;
            }
            let victim = hit.target;
            if !self.alive(victim)
                || !self.passive_active(victim, Ab::HOODWINK_MISTWOODS_WAYFARER)
                || self.wears_illusion(victim)
                || !self.has_ability_or_innate(victim, Ab::HOODWINK_MISTWOODS_WAYFARER)
            {
                i += 1;
                continue;
            }
            let Some(vpos) = self.pos(victim) else {
                i += 1;
                continue;
            };
            let radius = self.lv_aoe(victim, &HOODWINK_MISTWOODS_WAYFARER_V.radius, 0);
            let Some(tree) = self.nearest_mistwoods_tree(vpos, rules::units(radius)) else {
                i += 1;
                continue;
            };
            let chance = self.mistwoods_redirect_chance(victim);
            roll_idx += 1;
            let mut rng = self.rng.for_unit(
                Purpose::Evasion,
                wire_id(victim),
                (self.tick.wrapping_mul(31).wrapping_add(roll_idx) & 0xff) as u8,
            );
            if rng.below(100) < chance {
                // Acorn Shot's trees stand through it (measured on build 7029).
                if !self.is_acorn_tree(tree) {
                    self.fell_tree(tree, hit.source.unwrap_or(victim));
                }
                self.missed.push_back(Missed {
                    source: hit.source,
                    target: victim,
                });
                self.hits.remove(i);
            } else {
                i += 1;
            }
        }
    }

    fn is_acorn_tree(&self, tree: dotaoss_sim::game::Tree) -> bool {
        let dotaoss_sim::game::Tree::Planted(id) = tree else {
            return false;
        };
        self.trees
            .planted()
            .iter()
            .any(|planted| planted.id == id && planted.kind == dotaoss_proto::TreeKind::Acorn)
    }

    fn nearest_mistwoods_tree(&self, at: Vec2, reach: Fixed) -> Option<dotaoss_sim::game::Tree> {
        let is_bushwhack_tree = |pos: Vec2| self.hoodwink.traps.iter().any(|t| t.tree_pos == pos);
        let mut best: Option<(i64, dotaoss_sim::game::Tree)> = None;
        for tree in self.trees.planted() {
            if is_bushwhack_tree(tree.at) {
                continue;
            }
            let far = at.distance_squared(tree.at);
            if tree.at.within(at, reach) && best.is_none_or(|(b, _)| far < b) {
                best = Some((far, dotaoss_sim::game::Tree::Planted(tree.id)));
            }
        }
        let spots = self.trees.spots();
        let rooted = self
            .trees
            .rooted_near(at, i64::from(reach.raw))
            .filter(|&index| {
                let spot = spots[index];
                spot.within(at, reach) && !is_bushwhack_tree(spot)
            })
            .map(|index| (at.distance_squared(spots[index]), index))
            .min();
        match (best, rooted) {
            (Some((planted, _)), Some((far, index))) if far < planted => {
                Some(dotaoss_sim::game::Tree::Rooted(index))
            }
            (None, Some((_, index))) => Some(dotaoss_sim::game::Tree::Rooted(index)),
            _ => best.map(|(_, tree)| tree),
        }
    }

    /// Q — Acorn Shot: unit- or point-targeted bouncing instant attack. Point casts plant a
    /// temporary tree at the landing spot and bounce from it.
    pub fn cast_acorn_shot(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        let idx = lvl.min(3);
        let (from, to, _side) = self.point_aimed(cast)?;
        let target_unit = match target {
            Target::Unit(id) if !self.ability_auto_cast(caster, Ab::HOODWINK_ACORN_SHOT) => {
                Some(self.of_wire(id).filter(|&u| self.alive(u))?)
            }
            _ => None,
        };

        // L25L `+2 Acorn Shot Charges`.
        let adjust = self.consume_ability_charge(caster, Ab::HOODWINK_ACORN_SHOT)?;
        let speed = self
            .lv_int(caster, &HOODWINK_ACORN_SHOT_V.projectile_speed, idx)
            .max(1);
        let bounces = self
            .lv_int(caster, &HOODWINK_ACORN_SHOT_V.bounce_count, idx)
            .clamp(0, i32::from(u8::MAX)) as u8;
        let reflected = self.is_reflecting_cast();
        push_bounded(
            &mut self.hoodwink.acorns,
            MAX_ACORNS,
            AcornProj {
                caster,
                target_unit,
                pos: from,
                dest: to,
                speed,
                bounces_left: bounces,
                level: idx as u8,
                delay_ticks: 0,
                plant_tree: target_unit.is_none(),
                last_hit: None,
                ticks_left: 90,
                initial_unit_target: target_unit.is_some(),
                reflected,
            },
        );
        Some(adjust)
    }

    fn tick_acorns(&mut self) {
        let mut idx = 0;
        while idx < self.hoodwink.acorns.len() {
            let mut acorn = self.hoodwink.acorns[idx];
            if acorn.delay_ticks > 0 {
                acorn.delay_ticks -= 1;
                self.hoodwink.acorns[idx] = acorn;
                idx += 1;
                continue;
            }
            if let Some(tu) = acorn.target_unit
                && self.alive(tu)
                && let Some(p) = self.pos(tu)
            {
                acorn.dest = p;
            }
            let step = per_tick(Fixed::from_int(acorn.speed));
            let next = move_towards(acorn.pos, acorn.dest, step);
            let arrived = next == acorn.dest || acorn.ticks_left <= 1;
            if !arrived {
                acorn.pos = next;
                acorn.ticks_left -= 1;
                self.hoodwink.acorns[idx] = acorn;
                idx += 1;
                continue;
            }

            if let Some(bounce) = self.bounce_acorn(acorn) {
                self.hoodwink.acorns[idx] = bounce;
                idx += 1;
            } else {
                self.hoodwink.acorns.remove(idx);
            }
        }
    }

    fn bounce_acorn(&mut self, acorn: AcornProj) -> Option<AcornProj> {
        let lvl = usize::from(acorn.level);
        let impact_pos = acorn.dest;
        let mut hit_unit = None;
        if acorn.plant_tree {
            self.plant_acorn_tree(impact_pos);
        } else if let Some(victim) = acorn.target_unit
            && self.alive(victim)
            && self.foes(acorn.caster, victim)
        {
            if acorn.initial_unit_target
                && let Some(side) = self.team.get(acorn.caster).copied()
                && self.check_ability_spell_shield(
                    acorn.caster,
                    victim,
                    Ab::HOODWINK_ACORN_SHOT,
                    acorn.level + 1,
                    side,
                    acorn.reflected,
                )
            {
                return None;
            }
            self.apply_acorn_hit(acorn.caster, victim, lvl);
            hit_unit = Some(victim);
        }
        if acorn.bounces_left == 0 {
            return None;
        }
        let chosen = self.next_acorn_bounce_target(acorn, impact_pos, hit_unit)?;
        let next_dest = self.pos(chosen).unwrap_or(impact_pos);
        let delay = self
            .lv_ticks(acorn.caster, &HOODWINK_ACORN_SHOT_V.bounce_delay, lvl)
            .clamp(1, u32::from(u8::MAX)) as u8;
        Some(AcornProj {
            caster: acorn.caster,
            target_unit: Some(chosen),
            pos: impact_pos,
            dest: next_dest,
            speed: acorn.speed,
            bounces_left: acorn.bounces_left - 1,
            level: acorn.level,
            delay_ticks: delay,
            plant_tree: false,
            last_hit: hit_unit,
            ticks_left: 60,
            initial_unit_target: false,
            reflected: false,
        })
    }

    fn next_acorn_bounce_target(
        &mut self,
        acorn: AcornProj,
        impact_pos: Vec2,
        hit_unit: Option<Entity>,
    ) -> Option<Entity> {
        let lvl = usize::from(acorn.level);
        let bounce_r = self.lv_int(acorn.caster, &HOODWINK_ACORN_SHOT_V.bounce_range, lvl);
        let mut candidates = self.enemy_area_targets(
            acorn.caster,
            impact_pos,
            dotaoss_sim::game::Radius::aoe(bounce_r),
            true,
        );
        // A bounce finds what stands in the fog, but not what is invisible to Hoodwink's side.
        let side = self.team.get(acorn.caster).copied();
        candidates.retain(|&e| {
            let hidden = self.stats.get(e).is_some_and(|s| s.hides)
                && !side.is_some_and(|side| self.target_visible_to_side(e, side));
            Some(e) != hit_unit && !hidden
        });
        if candidates.is_empty() {
            return None;
        }
        candidates.sort_unstable_by_key(|&e| {
            (
                self.pos(e)
                    .map_or(i64::MAX, |p| p.distance_squared(impact_pos)),
                e.index(),
            )
        });
        let mut rng =
            self.rng
                .for_unit(Purpose::SeedShot, wire_id(acorn.caster), acorn.bounces_left);
        Some(candidates[rng.below(candidates.len() as u32) as usize])
    }

    fn apply_acorn_hit(&mut self, caster: Entity, victim: Entity, lvl: usize) {
        let bonus = self.lv_int(caster, &HOODWINK_ACORN_SHOT_V.acorn_shot_damage, lvl);
        let pct = self.lv_int(caster, &HOODWINK_ACORN_SHOT_V.base_damage_pct, lvl);
        let scale_bp = ((i64::from(pct) * i64::from(rules::NOMINAL_BP)) / 100)
            .clamp(0, i64::from(u16::MAX)) as u16;
        let mut spec = InstantAttackSpec::with_procs(
            caster,
            victim,
            dotaoss_core::Credit::Ability(Ab::HOODWINK_ACORN_SHOT),
        );
        spec.roll_damage = true;
        spec.post_scale_bonus_damage = bonus;
        spec.damage_scale_bp = scale_bp;
        self.perform_instant_attack(spec);

        let dur = self.lv_ticks(caster, &HOODWINK_ACORN_SHOT_V.debuff_duration, lvl);
        let slow_mod = self.laid_mod(Ef::HOODWINK_ACORN_SHOT_SLOW, caster, lvl);
        self.lay_mod(victim, slow_mod, caster, Ab::HOODWINK_ACORN_SHOT, dur);
    }

    /// W — Bushwhack: throws a net to target point; if a tree stands in the radius, pulls enemies
    /// to the nearest tree, stunning and dealing Magical DoT.
    pub fn cast_bushwhack(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let idx = lvl.min(3);
        let (from, to, _) = self.point_aimed(cast)?;
        let speed = self
            .lv_int(caster, &HOODWINK_BUSHWHACK_V.projectile_speed, idx)
            .max(1);
        let radius = self.lv_int(caster, &HOODWINK_BUSHWHACK_V.trap_radius, idx);
        push_bounded(
            &mut self.hoodwink.nets,
            MAX_NETS,
            BushwhackNet {
                caster,
                pos: from,
                dest: to,
                speed,
                radius,
                level: idx as u8,
                ticks_left: 90,
                decoy_stun_ticks: None,
            },
        );
        WENT_OFF
    }

    fn tick_nets(&mut self) {
        let mut idx = 0;
        while idx < self.hoodwink.nets.len() {
            let mut net = self.hoodwink.nets[idx];
            let step = per_tick(Fixed::from_int(net.speed));
            let next = move_towards(net.pos, net.dest, step);
            let arrived = next == net.dest || net.ticks_left <= 1;
            if arrived {
                self.hoodwink.nets.remove(idx);
                if net.decoy_stun_ticks.is_some() {
                    self.plant_acorn_tree(net.dest);
                }
                self.detonate_bushwhack(
                    net.caster,
                    net.dest,
                    net.radius,
                    usize::from(net.level),
                    net.decoy_stun_ticks.map(u32::from),
                );
            } else {
                net.pos = next;
                net.ticks_left -= 1;
                self.hoodwink.nets[idx] = net;
                idx += 1;
            }
        }
    }

    fn detonate_bushwhack(
        &mut self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        lvl: usize,
        stun_override: Option<u32>,
    ) {
        let widened_r = self.ability_reach(caster, Ab::HOODWINK_BUSHWHACK, radius);
        if self.trees.nearest(center, widened_r).is_none() {
            return;
        }
        let total_dmg = self.lv_int(caster, &HOODWINK_BUSHWHACK_V.total_damage, lvl);
        let base_dur = stun_override
            .unwrap_or_else(|| self.lv_ticks(caster, &HOODWINK_BUSHWHACK_V.debuff_duration, lvl));
        let interval = 9u16; // 0.3s beats
        let beats = (base_dur / u32::from(interval)).max(1);
        let per_beat = dotaoss_core::Damage::whole(total_dmg).ratio(1, i64::from(beats));
        let (amount, fraction) = Modifier::split_damage_amount(per_beat);
        let trap_mod = Mk::periodic(
            Ef::HOODWINK_BUSHWHACK_TRAP,
            period_of(interval),
            amount,
            Dk::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::ZERO,
            ModFlags::ZERO_VISION,
        );

        let Some(query) =
            self.enemy_area_query(caster, center, dotaoss_sim::game::Radius::aoe(radius), true)
        else {
            return;
        };
        for enemy in self.area_targets(query.seen_by(query.side)) {
            if !self.blocks_instant_effect(enemy, false)
                && let Some(tree_pos) = self
                    .pos(enemy)
                    .and_then(|pos| self.trees.nearest_in_area(pos, center, widened_r))
                    .and_then(|tree| self.trees.spot(tree))
            {
                self.trap_bushwhack_enemy(caster, enemy, tree_pos, trap_mod, fraction, base_dur);
            }
        }
    }

    fn trap_bushwhack_enemy(
        &mut self,
        caster: Entity,
        enemy: Entity,
        tree_pos: Vec2,
        trap_mod: dotaoss_core::DeltaModifier,
        fraction: u16,
        base_dur: u32,
    ) {
        let trap = Modifier::from_delta(
            trap_mod,
            Some(caster),
            Some(Inflictor::Ability(Ab::HOODWINK_BUSHWHACK)),
            Some(base_dur),
        )
        .with_damage_fraction(fraction);
        self.apply_modifier(
            ApplyCtx {
                target: enemy,
                resistance: SrRule::Apply,
                immunity: BkbRule::Respect,
            },
            trap,
        );
        self.hoodwink.traps.retain(|t| t.victim != enemy);
        push_bounded(
            &mut self.hoodwink.traps,
            MAX_TRAPS,
            BushwhackTrap {
                victim: enemy,
                tree_pos,
                dragged_by: Some(caster),
            },
        );
    }

    /// Drags a trapped unit until it hangs [`BUSHWHACK_STANDOFF`] from its tree, on the side it
    /// was caught on: one caught closer is pushed out that far.
    fn drag_to_bushwhack_tree(&mut self, caster: Entity, enemy: Entity, tree_pos: Vec2) {
        let Some(from) = self.pos(enemy) else {
            return;
        };
        let standoff = rules::units(BUSHWHACK_STANDOFF);
        let aim = if from == tree_pos {
            point_ahead(tree_pos, self.facing_of(enemy), standoff)
        } else {
            point_along(tree_pos, from, standoff)
        };
        let inflictor = Inflictor::Ability(Ab::HOODWINK_BUSHWHACK);
        let speed = Fixed::from_int(BUSHWHACK_PULL_SPEED);
        let drag = self.push_from(caster, inflictor, [from, clamp_to_map(aim)], speed);
        self.start_forced_motion(enemy, drag);
    }

    fn plant_acorn_tree(&mut self, at: Vec2) {
        self.trees.plant_kind(
            at,
            self.tick.saturating_add(ACORN_TREE_DURATION_TICKS),
            dotaoss_proto::TreeKind::Acorn,
        );
        self.lay_sight_block();
        self.lay_passability();
    }

    fn tick_traps(&mut self) {
        let mut idx = 0;
        while idx < self.hoodwink.traps.len() {
            let trap = self.hoodwink.traps[idx];
            if !self.alive(trap.victim)
                || !self.has_effect(trap.victim, Ef::HOODWINK_BUSHWHACK_TRAP)
            {
                self.hoodwink.traps.remove(idx);
                continue;
            }
            // If the bound tree was felled, release the trap immediately.
            let still_stands = self
                .trees
                .nearest(trap.tree_pos, rules::units(rules::TREE_RADIUS))
                .is_some();
            if !still_stands {
                self.remove_effect(
                    trap.victim,
                    RemovalReason::Removed,
                    Ef::HOODWINK_BUSHWHACK_TRAP,
                );
                self.hoodwink.traps.remove(idx);
            } else {
                if let Some(caster) = self.hoodwink.traps[idx].dragged_by.take() {
                    self.drag_to_bushwhack_tree(caster, trap.victim, trap.tree_pos);
                }
                idx += 1;
            }
        }
    }

    /// E — Scurry: spends a charge to grant bonus movement speed and tree-walking (`FREE_PATHING`).
    pub fn cast_scurry(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let idx = lvl.min(3);
        let adjust = self.consume_ability_charge(caster, Ab::HOODWINK_SCURRY)?;

        let dur = self.lv_ticks(caster, &HOODWINK_SCURRY_V.duration, idx);
        self.lay_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::HOODWINK_SCURRY_ACTIVE,
                self.laid_stat(Ef::HOODWINK_SCURRY_ACTIVE, caster, idx)
                    .delta,
                ModFlags::TREE_WALKING,
            ),
            caster,
            Ab::HOODWINK_SCURRY,
            dur.max(1),
        );
        Some(adjust)
    }

    /// Scepter — Decoy: turns caster invisible with bonus movement speed and spawns a decoy
    /// illusion that counter-Bushwhacks attackers when damaged.
    pub fn cast_decoy(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.alive(caster) {
            return None;
        }
        let tr = self.transform.get(caster).copied()?;
        let dur = self.lv_ticks(caster, &HOODWINK_DECOY_V.duration, 0).max(1);
        let radius = self.lv_int(caster, &HOODWINK_DECOY_V.decoy_detonate_radius, 0);
        let stun_ticks = self
            .lv_ticks(caster, &HOODWINK_DECOY_V.decoy_stun_duration, 0)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let taken_pct = self.lv_int(caster, &HOODWINK_DECOY_V.images_take_damage_percent, 0);
        let taken_bp = ((i64::from(taken_pct) * i64::from(rules::NOMINAL_BP)) / 100) as i32;

        self.lay_mod(
            caster,
            self.laid_mod(Ef::HOODWINK_DECOY_INVIS, caster, 0),
            caster,
            Ab::HOODWINK_DECOY,
            dur,
        );
        if let Some(illusion) = self.spawn_illusion(IllusionSpec {
            owner: caster,
            template_unit: caster,
            pos: tr.pos,
            facing: tr.facing,
            dealt_bp: 0,
            taken_bp: taken_bp.max(rules::NOMINAL_BP),
            item_potency: ItemPotency::ILLUSION,
            inflictor: Some(Inflictor::Ability(Ab::HOODWINK_DECOY)),
            lifetime: IllusionLifetime::OnIllusion(dur),
            bounty_override: Some((0, 0)),
            copy_hp_mana: true,
        }) {
            self.lay_mod(
                illusion,
                Mk::state(Ef::HOODWINK_DECOY_ILLUSION, ModFlags::NONE),
                caster,
                Ab::HOODWINK_DECOY,
                dur,
            );
            push_bounded(
                &mut self.hoodwink.decoys,
                MAX_DECOYS,
                DecoyEntry {
                    owner: caster,
                    illusion,
                    detonate_radius: radius,
                    stun_ticks,
                },
            );
            self.aim_decoy_sharpshooter(caster, illusion);
        }
        WENT_OFF
    }

    fn aim_decoy_sharpshooter(&mut self, caster: Entity, decoy: Entity) {
        let (Some(from), Some(&team)) = (self.pos(decoy), self.team.get(decoy)) else {
            return;
        };
        // A Decoy fires even for a Hoodwink who has not learned it (measured on build 7029).
        let level = self
            .learned_rank(caster, Ab::HOODWINK_SHARPSHOOTER)
            .unwrap_or(0);
        let range = self.lv_int(caster, &HOODWINK_SHARPSHOOTER_V.arrow_range, level);
        let query = dotaoss_sim::game::AreaQuery::enemies(
            team,
            from,
            rules::units(range),
            dotaoss_sim::game::Pierce::Bkb,
        )
        .of_kinds(dotaoss_core::UnitTargets::HERO)
        .seen_by(team);
        if let Some(to) = self
            .area_targets(query)
            .iter()
            .filter_map(|&unit| self.pos(unit))
            .min_by_key(|&pos| from.distance_squared(pos))
        {
            if let Some(transform) = self.transform.get_mut(decoy) {
                transform.facing = facing_towards(from, to);
            }
            self.begin_sharpshooter(decoy, level, from, to, Some(caster));
        }
    }

    /// A direct attack on a Decoy triggers its counter.
    #[inline(never)]
    pub fn on_damage_hoodwink(&mut self, felt: &[Landed]) {
        if !self.hoodwink.decoys.is_empty() {
            for blow in felt {
                if blow.attack
                    && blow.dealt_damage > dotaoss_core::Damage::ZERO
                    && let Some(attacker) = blow.source
                {
                    self.trigger_hoodwink_decoy(attacker, blow.target);
                }
            }
        }
    }

    pub fn trigger_hoodwink_decoy(&mut self, caster: Entity, target: Entity) {
        let Some(index) = self
            .hoodwink
            .decoys
            .iter()
            .position(|entry| entry.illusion == target && self.foes(entry.owner, caster))
        else {
            return;
        };
        let decoy = self.hoodwink.decoys.remove(index);
        let Some(pos) = self.pos(decoy.illusion) else {
            return;
        };
        self.despawn(decoy.illusion);
        let Some(aim) = self.pos(caster) else {
            return;
        };
        let speed = self
            .lv_int(decoy.owner, &HOODWINK_DECOY_V.projectile_speed, 0)
            .max(1);
        // It flies whole steps, so it lands up to one past where its attacker stood.
        let step = per_tick(Fixed::from_int(speed));
        let step = step.raw.max(1).unsigned_abs();
        let distance = isqrt64(pos.distance_squared(aim)).unsigned_abs();
        let ticks = distance.div_ceil(u64::from(step));
        let reach = Fixed {
            raw: ticks.saturating_mul(u64::from(step)) as i32,
        };
        let level = self
            .carried_level(decoy.owner, Ab::HOODWINK_BUSHWHACK)
            .saturating_sub(1);
        push_bounded(
            &mut self.hoodwink.nets,
            MAX_NETS,
            BushwhackNet {
                caster: decoy.owner,
                pos,
                dest: point_along(pos, aim, reach),
                speed,
                radius: decoy.detonate_radius,
                level,
                ticks_left: ticks.clamp(1, u64::from(u16::MAX)) as u16,
                decoy_stun_ticks: Some(decoy.stun_ticks),
            },
        );
    }

    /// Shard — Hunter's Boomerang: throws a curved returning boomerang dealing Magical damage
    /// and applying slow + incoming spell damage vulnerability mark.
    pub fn cast_hunters_boomerang(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let (from, to, _) = self.point_aimed(cast)?;
        let target_unit = match cast.target {
            Target::Unit(id) => self.of_wire(id).filter(|&u| self.alive(u)),
            _ => None,
        };
        let data = &HOODWINK_HUNTERS_BOOMERANG_V;
        let speed = self.lv_int(caster, &data.speed, 0).max(1);
        let min_t = self.lv_ticks(caster, &data.min_throw_duration, 0).max(1);
        let max_t = self
            .lv_ticks(caster, &data.max_throw_duration, 0)
            .max(min_t);
        let raw_t = ((i64::from(dist_units(from, to)) * i64::from(rules::TICKS_PER_SECOND))
            / i64::from(speed)) as u32;
        let leg_ticks = raw_t.clamp(min_t, max_t).min(u32::from(u16::MAX)) as u16;
        let spread = self.lv_aoe(caster, &data.spread, 0);
        let control = self.boomerang_control_point(caster, from, to, spread);
        let proj = BoomerangProj {
            caster,
            start: from,
            apex: to,
            control,
            returning: false,
            elapsed: 0,
            leg_ticks,
            radius: self.lv_int(caster, &data.radius, 0),
            damage: self.lv_int(caster, &data.damage, 0),
            slow_pct: self.lv_int(caster, &data.slow_pct, 0) as i16,
            spell_amp: self.lv_int(caster, &data.spell_amp, 0) as i16,
            mark_ticks: self
                .lv_ticks(caster, &data.mark_duration, 0)
                .clamp(1, u32::from(u16::MAX)) as u16,
            hit: Vec::new(),
            target_unit,
            reflected: self.is_reflecting_cast(),
        };
        push_bounded(&mut self.hoodwink.boomerangs, MAX_BOOMERANGS, proj);
        WENT_OFF
    }

    fn boomerang_control_point(&self, caster: Entity, from: Vec2, to: Vec2, spread: i32) -> Vec2 {
        let fallback = self.facing_of(caster);
        let (dx, dy, _) = unit_dir_milli(from, to, fallback);
        let mid = Vec2 {
            x: Fixed {
                raw: ((i64::from(from.x.raw) + i64::from(to.x.raw)) / 2) as i32,
            },
            y: Fixed {
                raw: ((i64::from(from.y.raw) + i64::from(to.y.raw)) / 2) as i32,
            },
        };
        let off = i64::from(rules::units(spread / 2).raw);
        Vec2 {
            x: Fixed {
                raw: (i64::from(mid.x.raw) - i64::from(dy) * off / 1000) as i32,
            },
            y: Fixed {
                raw: (i64::from(mid.y.raw) + i64::from(dx) * off / 1000) as i32,
            },
        }
    }

    fn tick_boomerangs(&mut self) {
        let boomerangs = std::mem::take(&mut self.hoodwink.boomerangs);
        let mut kept = Vec::with_capacity(boomerangs.len());
        for mut b in boomerangs {
            b.elapsed += 1;
            let (from, dest) = if b.returning {
                (b.apex, self.pos(b.caster).unwrap_or(b.start))
            } else {
                (b.start, b.apex)
            };
            let cur = quad_bezier(
                from,
                b.control,
                dest,
                i64::from(b.elapsed),
                i64::from(b.leg_ticks.max(1)),
            );
            self.hit_boomerang_enemies(&mut b, cur);
            if b.elapsed >= b.leg_ticks {
                if b.returning {
                    continue;
                }
                self.start_boomerang_return(&mut b);
            }
            kept.push(b);
        }
        // Merge any boomerangs spawned during impact (e.g. Lotus Orb reflection) without shifting
        // indices of in-flight boomerangs during iteration.
        let spawned = std::mem::take(&mut self.hoodwink.boomerangs);
        for b in spawned {
            push_bounded(&mut kept, MAX_BOOMERANGS, b);
        }
        self.hoodwink.boomerangs = kept;
    }

    fn hit_boomerang_enemies(&mut self, b: &mut BoomerangProj, cur: Vec2) {
        let mark_mod = dotaoss_sim::game::StatBuff {
            effect: Ef::HOODWINK_BOOMERANG_MARK,
            buff: Buff::flat(&[
                (Stat::MovePct, -i32::from(b.slow_pct)),
                (Stat::SpellAmpTakenPct, i32::from(b.spell_amp)),
            ]),
            undispellable: false,
        };
        for enemy in self.enemy_area_targets(
            b.caster,
            cur,
            dotaoss_sim::game::Radius::aoe(b.radius),
            true,
        ) {
            if b.hit.contains(&enemy) {
                continue;
            }
            b.hit.push(enemy);
            if b.target_unit == Some(enemy) {
                b.target_unit = None;
                if let Some(side) = self.team.get(b.caster).copied()
                    && self.check_ability_spell_shield(
                        b.caster,
                        enemy,
                        Ab::HOODWINK_HUNTERS_BOOMERANG,
                        1,
                        side,
                        b.reflected,
                    )
                {
                    continue;
                }
            }
            self.hits.push_back(Hit::spell_damage(
                Some(b.caster),
                dotaoss_core::Credit::Ability(Ab::HOODWINK_HUNTERS_BOOMERANG),
                enemy,
                b.damage,
                Dk::Magical,
            ));
            self.lay_mod(
                enemy,
                mark_mod,
                b.caster,
                Ab::HOODWINK_HUNTERS_BOOMERANG,
                u32::from(b.mark_ticks),
            );
        }
    }

    fn start_boomerang_return(&self, b: &mut BoomerangProj) {
        // Flip to return leg curving on the opposite side.
        let cur_caster = self.pos(b.caster).unwrap_or(b.start);
        let mid = Vec2 {
            x: Fixed {
                raw: ((i64::from(b.apex.x.raw) + i64::from(cur_caster.x.raw)) / 2) as i32,
            },
            y: Fixed {
                raw: ((i64::from(b.apex.y.raw) + i64::from(cur_caster.y.raw)) / 2) as i32,
            },
        };
        let mirror = Vec2 {
            x: Fixed {
                raw: (2 * i64::from(mid.x.raw) - i64::from(b.control.x.raw)) as i32,
            },
            y: Fixed {
                raw: (2 * i64::from(mid.y.raw) - i64::from(b.control.y.raw)) as i32,
            },
        };
        b.returning = true;
        b.elapsed = 0;
        b.control = mirror;
    }

    /// R — Sharpshooter: begins charging a high-speed bolt along the aimed direction.
    pub fn cast_sharpshooter(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let (from, to, _) = self.point_aimed(cast)?;
        if self
            .hoodwink
            .sharpshooters
            .iter()
            .any(|s| s.caster == caster)
        {
            return None;
        }
        self.begin_sharpshooter(caster, lvl.min(2), from, to, None);
        WENT_OFF
    }

    fn begin_sharpshooter(
        &mut self,
        caster: Entity,
        idx: usize,
        from: Vec2,
        to: Vec2,
        decoy_owner: Option<Entity>,
    ) {
        let fallback = self.facing_of(caster);
        let (dx, dy, facing) = unit_dir_milli(from, to, fallback);
        if let Some(transform) = self.transform.get_mut(caster) {
            transform.facing = facing;
        }
        let max_charge = self
            .lv_ticks(
                decoy_owner.unwrap_or(caster),
                &HOODWINK_SHARPSHOOTER_V.max_charge_time,
                idx,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let misfire = self
            .lv_ticks(
                decoy_owner.unwrap_or(caster),
                &HOODWINK_SHARPSHOOTER_V.misfire_time,
                idx,
            )
            .clamp(u32::from(max_charge), u32::from(u16::MAX)) as u16;
        // The spawned Decoy spends its first charge tick immediately.
        let misfire = misfire.saturating_sub(u16::from(decoy_owner.is_some()));

        if self.hoodwink.sharpshooters.len() >= MAX_SHARPSHOOTERS {
            self.hoodwink.sharpshooters.remove(0);
        }
        let charge = SharpshooterCharge {
            caster,
            dir_x_milli: dx as i16,
            dir_y_milli: dy as i16,
            started_tick: self.tick,
            max_charge_ticks: max_charge,
            misfire_ticks: misfire,
            level: idx as u8,
            decoy_owner,
        };
        let initial_pct = self.sharpshooter_charge_pct(charge);
        self.hoodwink.sharpshooters.push(charge);
        self.lay_mod(
            caster,
            Mk::Counter {
                effect: Ef::HOODWINK_SHARPSHOOTER_WINDUP,
                count: initial_pct,
            },
            caster,
            Ab::HOODWINK_SHARPSHOOTER,
            u32::from(misfire).saturating_add(1),
        );
        self.forget_walk(caster);
    }

    fn sharpshooter_charge_pct(&self, charge: SharpshooterCharge) -> u32 {
        let owner = charge.decoy_owner.unwrap_or(charge.caster);
        let lvl = usize::from(charge.level);
        let elapsed = self
            .tick
            .saturating_sub(charge.started_tick)
            .min(u32::from(charge.max_charge_ticks));
        let base_power_milli = self
            .lv(owner, &HOODWINK_SHARPSHOOTER_V.base_power, lvl)
            .0
            .clamp(0, 1000);
        let gained_milli = 1000 * elapsed as i32 / i32::from(charge.max_charge_ticks.max(1));
        let power_milli = (base_power_milli + gained_milli).min(1000);
        (power_milli / 10) as u32
    }

    /// Sub-ability — Sharpshooter Release: fires the charged Sharpshooter bolt immediately.
    pub fn cast_sharpshooter_release(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let pos = self
            .hoodwink
            .sharpshooters
            .iter()
            .position(|s| s.caster == caster)?;
        let charge = self.hoodwink.sharpshooters.remove(pos);
        self.fire_sharpshooter_bolt(charge);
        WENT_OFF
    }

    fn fire_sharpshooter_bolt(&mut self, charge: SharpshooterCharge) {
        self.remove_effect(
            charge.caster,
            RemovalReason::Replaced,
            Ef::HOODWINK_SHARPSHOOTER_WINDUP,
        );
        let Some(from) = self.pos(charge.caster) else {
            return;
        };
        let Some(team) = self.team.get(charge.caster).copied() else {
            return;
        };
        let lvl = usize::from(charge.level);
        let caster = charge.decoy_owner.unwrap_or(charge.caster);
        let elapsed = self
            .tick
            .saturating_sub(charge.started_tick)
            .min(u32::from(charge.max_charge_ticks));
        // Its power grows by the whole of it over `max_charge_time`, from `base_power`, so it is
        // full before then (measured on build 7029).
        let base_power_milli = self
            .lv(caster, &HOODWINK_SHARPSHOOTER_V.base_power, lvl)
            .0
            .clamp(0, 1000);
        let gained_milli = 1000 * elapsed as i32 / i32::from(charge.max_charge_ticks.max(1));
        let power_milli = (base_power_milli + gained_milli).min(1000);
        let max_dmg = self.lv_int(caster, &HOODWINK_SHARPSHOOTER_V.max_damage, lvl);
        let damage_pct = charge.decoy_owner.map_or(100, |owner| {
            self.lv_int(owner, &HOODWINK_DECOY_V.sharpshooter_damage_pct, 0)
        });
        let damage = (i64::from(max_dmg) * i64::from(power_milli) * i64::from(damage_pct) / 100_000)
            .max(1) as i32;
        let max_debuff = self.lv_ticks(
            caster,
            &HOODWINK_SHARPSHOOTER_V.max_slow_debuff_duration,
            lvl,
        );
        let debuff_ticks = ((i64::from(max_debuff) * i64::from(power_milli)) / 1000)
            .clamp(1, i64::from(u16::MAX)) as u16;
        let speed = self
            .lv_int(caster, &HOODWINK_SHARPSHOOTER_V.arrow_speed, lvl)
            .max(1);
        let width = self.lv_aoe(caster, &HOODWINK_SHARPSHOOTER_V.arrow_width, lvl);
        let range = self.lv_int(caster, &HOODWINK_SHARPSHOOTER_V.arrow_range, lvl);
        let vision = self.lv_aoe(caster, &HOODWINK_SHARPSHOOTER_V.arrow_vision, lvl);
        let slow_pct = -self
            .laid_stat(Ef::HOODWINK_SHARPSHOOTER_DEBUFF, caster, lvl)
            .delta
            .move_speed_pct();

        push_bounded(
            &mut self.hoodwink.bolts,
            MAX_BOLTS,
            SharpshooterBolt {
                caster: charge.caster,
                team,
                pos: from,
                dir_x_milli: charge.dir_x_milli,
                dir_y_milli: charge.dir_y_milli,
                speed,
                width,
                vision,
                remaining_dist: range,
                damage,
                slow_pct,
                debuff_ticks,
                hit_creeps: Vec::new(),
                decoy_owner: charge.decoy_owner,
            },
        );

        self.recoil_from_sharpshooter(charge, from, lvl);
    }

    fn recoil_from_sharpshooter(&mut self, charge: SharpshooterCharge, from: Vec2, lvl: usize) {
        // Backward recoil.
        if self.alive(charge.caster) && !self.rooted_or_leashed(charge.caster) {
            let owner = charge.decoy_owner.unwrap_or(charge.caster);
            let recoil_dist = self.lv_int(owner, &HOODWINK_SHARPSHOOTER_V.recoil_distance, lvl);
            let recoil_ticks = self
                .lv_ticks(owner, &HOODWINK_SHARPSHOOTER_V.recoil_duration, lvl)
                .clamp(1, u32::from(u16::MAX)) as u16;
            let raw_dist = i64::from(rules::units(recoil_dist).raw);
            let dest = clamp_to_map(Vec2 {
                x: Fixed {
                    raw: (i64::from(from.x.raw) - i64::from(charge.dir_x_milli) * raw_dist / 1000)
                        as i32,
                },
                y: Fixed {
                    raw: (i64::from(from.y.raw) - i64::from(charge.dir_y_milli) * raw_dist / 1000)
                        as i32,
                },
            });
            self.hoodwink.recoils.retain(|r| r.caster != charge.caster);
            push_bounded(
                &mut self.hoodwink.recoils,
                MAX_RECOILS,
                SharpshooterRecoil {
                    caster: charge.caster,
                    from,
                    dest,
                    elapsed: 0,
                    total_ticks: recoil_ticks,
                },
            );
            self.lay_mod(
                charge.caster,
                Mk::state(Ef::HOODWINK_SHARPSHOOTER_RECOIL, ModFlags::NONE),
                charge.caster,
                Ab::HOODWINK_SHARPSHOOTER,
                u32::from(recoil_ticks).saturating_add(1),
            );
        }
    }

    /// While she charges, Hoodwink turns her aim towards where she is ordered, at `turn_rate`
    /// degrees a second.
    fn turn_sharpshooter(&mut self, charge: &mut SharpshooterCharge) {
        let Some(&Transform { pos, facing }) = self.transform.get(charge.caster) else {
            return;
        };
        let to = match self.orders.get(charge.caster).map(|orders| orders.current) {
            Some(UnitOrder::Move { pos } | UnitOrder::AttackMove { pos }) => pos,
            Some(UnitOrder::Direction { by }) => pos + by,
            Some(UnitOrder::Attack { last_seen, .. } | UnitOrder::Follow { last_seen, .. }) => {
                last_seen
            }
            _ => return,
        };
        if to == pos {
            return;
        }
        let level = usize::from(charge.level);
        let degrees = self.lv_int(charge.caster, &HOODWINK_SHARPSHOOTER_V.turn_rate, level);
        let rate = degrees_to_brads(degrees) / rules::TICKS_PER_SECOND as u16;
        let (dx, dy, wanted) = unit_dir_milli(pos, to, facing);
        let turned = turn_towards(facing, wanted, rate);
        let (dx, dy) = if turned == wanted {
            (dx, dy)
        } else {
            let (dx, dy, _) = unit_dir_milli(pos, pos, turned);
            (dx, dy)
        };
        (charge.dir_x_milli, charge.dir_y_milli) = (dx as i16, dy as i16);
        if let Some(transform) = self.transform.get_mut(charge.caster) {
            transform.facing = turned;
        }
    }

    fn tick_sharpshooters(&mut self) {
        let mut idx = 0;
        while idx < self.hoodwink.sharpshooters.len() {
            let mut charge = self.hoodwink.sharpshooters[idx];
            let age = self.tick.saturating_sub(charge.started_tick);
            // No disable ends the charge or looses it early (measured on build 7029).
            if !self.alive(charge.caster) {
                self.hoodwink.sharpshooters.remove(idx);
            } else if age >= u32::from(charge.misfire_ticks) {
                self.hoodwink.sharpshooters.remove(idx);
                self.fire_sharpshooter_bolt(charge);
            } else {
                self.turn_sharpshooter(&mut charge);
                let pct = self.sharpshooter_charge_pct(charge);
                if let Some(mods) = self.modifiers.get_mut(charge.caster) {
                    for h in mods.iter_mut() {
                        if let Mk::Counter {
                            effect: Ef::HOODWINK_SHARPSHOOTER_WINDUP,
                            count,
                        } = &mut h.kind
                        {
                            *count = pct;
                        }
                    }
                }
                self.hoodwink.sharpshooters[idx] = charge;
                idx += 1;
            }
        }
    }

    fn tick_bolts(&mut self) {
        retain_state!(self.hoodwink.bolts, |bolt| self
            .advance_sharpshooter_bolt(bolt));
    }

    fn advance_sharpshooter_bolt(&mut self, bolt: &mut SharpshooterBolt) -> bool {
        let step_units = (bolt.speed / rules::TICKS_PER_SECOND as i32).max(1);
        let move_units = step_units.min(bolt.remaining_dist);
        let raw_step = i64::from(rules::units(move_units).raw);
        let next = Vec2 {
            x: Fixed {
                raw: (i64::from(bolt.pos.x.raw) + i64::from(bolt.dir_x_milli) * raw_step / 1000)
                    as i32,
            },
            y: Fixed {
                raw: (i64::from(bolt.pos.y.raw) + i64::from(bolt.dir_y_milli) * raw_step / 1000)
                    as i32,
            },
        };

        let pad = rules::units(bolt.width);
        let query = dotaoss_sim::game::AreaQuery::enemies(
            bolt.team,
            bolt.pos,
            pad,
            dotaoss_sim::game::Pierce::Bkb,
        )
        .of_kinds(dotaoss_core::UnitTargets::HERO.and(dotaoss_core::UnitTargets::CREEP));
        let mut contacts = self.area_targets_along(query, next);
        contacts.sort_unstable_by_key(|&unit| {
            (
                self.pos(unit)
                    .map_or(i64::MAX, |at| at.distance_squared(bolt.pos)),
                unit,
            )
        });
        for victim in contacts {
            if self.is_hero_or_creep_hero(victim) {
                self.apply_sharpshooter_hit(bolt, victim, bolt.damage);
                return false;
            }
            if !bolt.hit_creeps.contains(&victim) {
                bolt.hit_creeps.push(victim);
                self.apply_sharpshooter_hit(bolt, victim, bolt.damage / 2);
            }
        }
        bolt.pos = next;
        bolt.remaining_dist -= move_units;
        bolt.remaining_dist > 0
    }

    fn apply_sharpshooter_hit(&mut self, bolt: &SharpshooterBolt, victim: Entity, damage: i32) {
        let owner = bolt.decoy_owner.unwrap_or(bolt.caster);
        let credit = if self.entities.contains(bolt.caster) {
            bolt.caster
        } else {
            owner
        };
        self.hits.push_back(Hit::spell_damage(
            Some(credit),
            dotaoss_core::Credit::Ability(Ab::HOODWINK_SHARPSHOOTER),
            victim,
            damage,
            Dk::Magical,
        ));
        let debuff = Mk::stat_mod(
            Ef::HOODWINK_SHARPSHOOTER_DEBUFF,
            StatDelta {
                move_speed_bp: percent_to_bp(-bolt.slow_pct),
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );
        self.lay_mod(
            victim,
            debuff,
            credit,
            Ab::HOODWINK_SHARPSHOOTER,
            u32::from(bolt.debuff_ticks),
        );
    }

    fn tick_recoils(&mut self) {
        let mut idx = 0;
        while idx < self.hoodwink.recoils.len() {
            let mut r = self.hoodwink.recoils[idx];
            if !self.alive(r.caster) {
                self.hoodwink.recoils.remove(idx);
                continue;
            }
            r.elapsed += 1;
            let dur = i64::from(r.total_ticks.max(1));
            let el = i64::from(r.elapsed.min(r.total_ticks));
            let before = self.pos(r.caster).unwrap_or(r.from);
            let next = Vec2 {
                x: Fixed {
                    raw: (i64::from(r.from.x.raw)
                        + (i64::from(r.dest.x.raw) - i64::from(r.from.x.raw)) * el / dur)
                        as i32,
                },
                y: Fixed {
                    raw: (i64::from(r.from.y.raw)
                        + (i64::from(r.dest.y.raw) - i64::from(r.from.y.raw)) * el / dur)
                        as i32,
                },
            };
            self.fell_trees_along(before, next, 100, r.caster);
            if r.elapsed >= r.total_ticks {
                self.hoodwink.recoils.remove(idx);
                self.remove_stat_effect(
                    r.caster,
                    RemovalReason::Replaced,
                    Ef::HOODWINK_SHARPSHOOTER_RECOIL,
                );
                let landed = self.settle_landing_for(r.caster, r.dest).at;
                if let Some(tr) = self.transform.get_mut(r.caster) {
                    tr.step_to(landed);
                }
                self.forget_walk(r.caster);
            } else {
                if let Some(tr) = self.transform.get_mut(r.caster) {
                    tr.step_to(next);
                }
                self.forget_walk(r.caster);
                self.hoodwink.recoils[idx] = r;
                idx += 1;
            }
        }
    }

    /// Per-tick Hoodwink state update.
    #[inline(never)]
    pub fn tick_hoodwink(&mut self) {
        if self.hoodwink.acorns.is_empty()
            && self.hoodwink.nets.is_empty()
            && self.hoodwink.traps.is_empty()
            && self.hoodwink.decoys.is_empty()
            && self.hoodwink.boomerangs.is_empty()
            && self.hoodwink.sharpshooters.is_empty()
            && self.hoodwink.bolts.is_empty()
            && self.hoodwink.recoils.is_empty()
        {
            return;
        }
        self.tick_acorns();
        self.tick_traps();
        self.tick_nets();
        let decoys = std::mem::take(&mut self.hoodwink.decoys);
        self.hoodwink.decoys = decoys
            .into_iter()
            .filter(|d| self.entities.contains(d.illusion) && self.alive(d.illusion))
            .collect();
        self.tick_boomerangs();
        self.tick_sharpshooters();
        self.tick_bolts();
        self.tick_recoils();
    }

    /// Cleans Hoodwink per-unit state on death, reincarnation, or hero reset.
    #[inline(never)]
    pub fn teardown_hoodwink(&mut self, entity: Entity, full: bool) {
        self.hoodwink.traps.retain(|t| t.victim != entity);
        self.hoodwink.sharpshooters.retain(|s| s.caster != entity);
        self.hoodwink.recoils.retain(|r| r.caster != entity);
        let old_decoys: Vec<Entity> = self
            .hoodwink
            .decoys
            .iter()
            .filter(|d| d.owner == entity || d.illusion == entity)
            .map(|d| d.illusion)
            .collect();
        self.hoodwink
            .decoys
            .retain(|d| d.owner != entity && d.illusion != entity);
        for ill in old_decoys {
            if ill != entity && self.entities.contains(ill) {
                self.despawn(ill);
            }
        }
        if full {
            self.hoodwink.acorns.retain(|a| a.caster != entity);
            self.hoodwink.nets.retain(|n| n.caster != entity);
            self.hoodwink.boomerangs.retain(|b| b.caster != entity);
            if !self.wears_illusion(entity) {
                self.hoodwink
                    .bolts
                    .retain(|b| b.caster != entity && b.decoy_owner != Some(entity));
            }
        }
    }
}
