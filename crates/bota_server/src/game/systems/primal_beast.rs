//! Primal Beast (`npc_dota_hero_primal_beast`) abilities: Colossal (innate),
//! Onslaught & Release, Trample, Uproar (with Scepter breaking waves), Rock Throw (Shard),
//! and Pulverize.

use bota_core::heroes::primal_beast::ROCK_THROW_DATA;
use bota_core::{
    Buff, Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, Stat, StatDelta,
    clamp_to_map, facing_towards, isqrt64, per_tick, point_ahead, point_along, rules,
};
use bota_proto::{AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Target, Vec2};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    Allegiance, CooldownAdjust, MAX_ONSLAUGHTS, MAX_PULVERIZES, MAX_ROCK_THROWS, MAX_TRAMPLES,
    MAX_UPROAR_WAVES, OnslaughtPhase, OnslaughtState, Pierce, PulverizeChannel, Radius,
    RemovalReason, RockThrowFlight, TrampleState, UproarScepterWave, WaveSpell, World, level_of,
    plain,
};
use bota_core::heroes::primal_beast::data::{
    PRIMAL_BEAST_COLOSSAL_V as COLOSSAL_V, PRIMAL_BEAST_ONSLAUGHT_V as ONSLAUGHT_V,
    PRIMAL_BEAST_PULVERIZE_V as PULVERIZE_V, PRIMAL_BEAST_ROCK_THROW_V as ROCK_THROW_V,
    PRIMAL_BEAST_TRAMPLE_V as TRAMPLE_V, PRIMAL_BEAST_UPROAR_V as UPROAR_V,
};

fn unit_dir(from: Vec2, to: Vec2, facing: Angle) -> Vec2 {
    if to == from {
        return point_ahead(Vec2::ZERO, facing, Fixed::ONE);
    }
    let delta = to - from;
    let len = isqrt64(delta.length_squared()).max(1);
    Vec2 {
        x: Fixed {
            raw: (i64::from(delta.x.raw) * i64::from(Fixed::ONE.raw) / len) as i32,
        },
        y: Fixed {
            raw: (i64::from(delta.y.raw) * i64::from(Fixed::ONE.raw) / len) as i32,
        },
    }
}

impl World {
    /// Whether `entity` is currently winding up or rushing with Onslaught.
    pub(crate) fn is_onslaught_active(&self, entity: Entity) -> bool {
        self.primal_beast
            .onslaughts
            .iter()
            .any(|o| o.caster == entity)
    }

    /// Whether `entity` is currently grabbed by Primal Beast's Pulverize.
    pub(crate) fn is_pulverized(&self, entity: Entity) -> bool {
        self.primal_beast
            .pulverizes
            .iter()
            .any(|p| p.victim == entity)
    }

    fn settle_onslaught_landing(&mut self, caster: Entity) {
        if let Some(pos) = self.pos(caster) {
            let landed = self.resolve_landing_for(caster, pos).at;
            if let Some(t) = self.transform.get_mut(caster) {
                t.step_to(landed);
            }
            self.forget_walk(caster);
        }
    }

    /// Q — Onslaught: channels charge-up up to `chargeup_time`, then rushes forward destroying
    /// trees, dealing Physical damage, knocking back, and stunning enemies along the path.
    pub(crate) fn cast_onslaught(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::ONSLAUGHT, target, Some(0))
        else {
            return false;
        };
        if self.rooted(caster) || self.leashed(caster) {
            return false;
        }
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let aim_facing = if to == from {
            fallback
        } else {
            facing_towards(from, to)
        };
        if let Some(t) = self.transform.get_mut(caster) {
            t.facing = aim_facing;
        }
        let dir = unit_dir(from, to, aim_facing);
        let max_windup = self
            .lv_ticks(caster, &ONSLAUGHT_V.chargeup_time, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let max_charge = self
            .lv_ticks(caster, &ONSLAUGHT_V.max_charge_time, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let speed = self.lv_int(caster, &ONSLAUGHT_V.charge_speed, level).max(1);
        let kb_radius = self.lv_int(caster, &ONSLAUGHT_V.knockback_radius, level);
        let kb_dist = self.lv_int(caster, &ONSLAUGHT_V.knockback_distance, level);
        let kb_ticks = self
            .lv_ticks(caster, &ONSLAUGHT_V.knockback_duration, level)
            .max(1);
        let damage = self.lv_int(caster, &ONSLAUGHT_V.knockback_damage, level);
        let stun_ticks = self
            .lv_ticks(caster, &ONSLAUGHT_V.stun_duration, level)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Physical);

        self.begin_onslaught_windup(caster, max_windup);
        self.primal_beast.onslaughts.push(OnslaughtState {
            caster,
            team: side,
            level: level as u8,
            phase: OnslaughtPhase::Windup,
            dir,
            elapsed_ticks: 0,
            max_windup_ticks: max_windup,
            max_charge_ticks: max_charge,
            speed_per_tick: per_tick(rules::units(speed)),
            distance_left: Fixed::ZERO,
            knockback_radius: kb_radius,
            knockback_dist: kb_dist,
            knockback_ticks: kb_ticks,
            damage,
            damage_amp_bp: amp,
            stun_ticks,
            hit: Vec::new(),
        });
        true
    }

    fn begin_onslaught_windup(&mut self, caster: Entity, max_windup: u16) {
        self.end_onslaught_of(caster);
        if self.primal_beast.onslaughts.len() >= MAX_ONSLAUGHTS {
            let evicted = self.primal_beast.onslaughts.remove(0);
            self.clear_onslaught_mods(evicted.caster);
        }
        self.apply_ability_mod(
            caster,
            Mk::state(Ef::ONSLAUGHT_WINDUP, ModFlags::NONE),
            Some(caster),
            Ab::ONSLAUGHT,
            Some(u32::from(max_windup) + 2),
        );
        self.forget_walk(caster);
        self.ensure_stats(caster);
    }

    /// F — Onslaught Release (`primal_beast_onslaught_release`): launches the rush early during
    /// windup, or stops an active rush.
    pub(crate) fn cast_onslaught_release(&mut self, caster: Entity) -> bool {
        let Some(idx) = self
            .primal_beast
            .onslaughts
            .iter()
            .position(|o| o.caster == caster)
        else {
            return false;
        };
        let phase = self.primal_beast.onslaughts[idx].phase;
        match phase {
            OnslaughtPhase::Windup => {
                self.launch_onslaught_rush(idx);
                true
            }
            OnslaughtPhase::Rush => {
                let removed = self.primal_beast.onslaughts.remove(idx);
                self.settle_onslaught_landing(removed.caster);
                self.clear_onslaught_mods(removed.caster);
                true
            }
        }
    }

    fn launch_onslaught_rush(&mut self, idx: usize) {
        let (caster, lvl, elapsed, max_charge) = {
            let o = &self.primal_beast.onslaughts[idx];
            (
                o.caster,
                usize::from(o.level),
                o.elapsed_ticks,
                o.max_charge_ticks,
            )
        };
        let base_power_bp = ((i64::from(self.lv_fixed(caster, &ONSLAUGHT_V.base_power, lvl).raw)
            * 10_000)
            >> Fixed::FRAC_BITS)
            .clamp(500, 10_000) as i32;
        let frac_bp = ((i64::from(elapsed) * 10_000) / i64::from(max_charge.max(1)))
            .clamp(i64::from(base_power_bp), 10_000) as i32;
        let max_dist = self.lv_int(caster, &ONSLAUGHT_V.max_distance, lvl);
        let dist = ((i64::from(max_dist) * i64::from(frac_bp)) / 10_000).max(1) as i32;

        let o = &mut self.primal_beast.onslaughts[idx];
        o.phase = OnslaughtPhase::Rush;
        o.distance_left = rules::units(dist);
        o.damage = ((i64::from(o.damage) * i64::from(frac_bp)) / 10_000).max(1) as i32;
        o.stun_ticks = ((i64::from(o.stun_ticks) * i64::from(frac_bp)) / 10_000).max(1) as u32;

        self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::ONSLAUGHT_WINDUP
        });
        self.set_order(caster, crate::game::UnitOrder::Idle);
        self.apply_ability_stat_mod(
            caster,
            Mk::state(Ef::ONSLAUGHT_RUSH, ModFlags::NONE),
            Some(caster),
            Ab::ONSLAUGHT,
            None,
        );
    }

    fn end_onslaught_of(&mut self, caster: Entity) {
        self.primal_beast.onslaughts.retain(|o| o.caster != caster);
        self.clear_onslaught_mods(caster);
    }

    fn clear_onslaught_mods(&mut self, caster: Entity) {
        self.remove_stat_modifiers_where(caster, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::ONSLAUGHT_WINDUP | Ef::ONSLAUGHT_RUSH
            )
        });
    }

    /// W — Trample: disarms Primal Beast and deals AoE Magical damage every `step_distance`
    /// traveled (scaling with attack damage + Colossal L25 talent).
    pub(crate) fn cast_trample(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(pos) = self.pos(caster) else {
            return false;
        };
        let dur = self
            .lv_ticks(caster, &TRAMPLE_V.duration, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let unslowable = self.lv_int(caster, &TRAMPLE_V.unslowable, level) > 0;
        let flags = if unslowable {
            ModFlags::UNSLOWABLE
        } else {
            ModFlags::NONE
        };
        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::TRAMPLE,
                self.laid_stat(Ef::TRAMPLE, caster, level).delta,
                flags,
            ),
            Some(caster),
            Ab::TRAMPLE,
            Some(u32::from(dur)),
        );

        self.primal_beast.tramples.retain(|t| t.caster != caster);
        if self.primal_beast.tramples.len() >= MAX_TRAMPLES {
            self.primal_beast.tramples.remove(0);
        }
        self.primal_beast.tramples.push(TrampleState {
            caster,
            level: level as u8,
            last_pos: pos,
            distance_accum: Fixed::ZERO,
            remaining_ticks: dur,
        });
        true
    }

    /// E — Uproar active roar: consumes accumulated Uproar stacks for bonus attack damage, armor,
    /// AoE enemy slow, optional L20 basic dispel, and Scepter breaking projectile waves.
    pub(crate) fn cast_uproar(&mut self, caster: Entity, level: usize) -> Option<CooldownAdjust> {
        if !self.alive(caster) {
            return None;
        }
        let stacks = self.uproar_stacks(caster);
        if stacks == 0 {
            return None;
        }
        self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::UPROAR_STACKS
        });

        let should_dispel = self.lv_int(caster, &UPROAR_V.should_dispell, level) > 0;
        if should_dispel {
            self.dispel(
                caster,
                crate::game::Dispel::Debuffs,
                crate::game::DispelPower::Basic,
            );
        }

        let roar_ticks = self.lv_ticks(caster, &UPROAR_V.roar_duration, level).max(1);

        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::UPROAR_ROAR,
                self.uproar_stat(Ef::UPROAR_ROAR, caster, level, stacks),
                ModFlags::NONE,
            ),
            Some(caster),
            Ab::UPROAR,
            Some(roar_ticks),
        );

        self.slow_with_uproar(caster, level, stacks);

        self.schedule_uproar_waves(caster, level, stacks);

        Some(CooldownAdjust::Set(roar_ticks))
    }

    /// What `effect` does for the `stacks` Uproar stacks a roar consumed.
    fn uproar_stat(&self, effect: Ef, caster: Entity, level: usize, stacks: u16) -> StatDelta {
        let values = self.caster_values(caster);
        let laying = Laying::new(level, &values).with_stacks(stacks);
        Self::effect_stat(effect, &laying).delta
    }

    fn slow_with_uproar(&mut self, caster: Entity, level: usize, stacks: u16) {
        let slow_ticks = self.lv_ticks(caster, &UPROAR_V.slow_duration, level).max(1);
        let radius = self.lv_int(caster, &UPROAR_V.radius, level);
        let slow = self.uproar_stat(Ef::UPROAR_SLOW, caster, level, stacks);

        if let Some(pos) = self.pos(caster) {
            let victims =
                self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(radius), true);
            for victim in victims {
                self.apply_ability_stat_mod(
                    victim,
                    Mk::stat_mod(Ef::UPROAR_SLOW, slow, ModFlags::NONE),
                    Some(caster),
                    Ab::UPROAR,
                    Some(slow_ticks),
                );
            }
        }
    }

    fn schedule_uproar_waves(&mut self, caster: Entity, level: usize, stacks: u16) {
        // Scepter: schedules radial waves of breaking projectiles.
        let waves = self.lv_int(caster, &UPROAR_V.projectile_waves, level);
        let per_stack = self.lv_int(caster, &UPROAR_V.projectiles_per_stack, level);
        if waves > 0 && per_stack > 0 {
            let team = self
                .team
                .get(caster)
                .copied()
                .unwrap_or(bota_proto::Team::Radiant);
            let distance = self.lv_aoe(caster, &UPROAR_V.projectile_distance, level);
            let width = self.lv_int(caster, &UPROAR_V.projectile_width, level);
            let speed = self
                .lv_int(caster, &UPROAR_V.projectile_speed, level)
                .max(1);
            let damage = self.lv_int(caster, &UPROAR_V.projectile_damage, level);
            let delay = self
                .lv_ticks(caster, &UPROAR_V.split_delay, level)
                .clamp(1, u32::from(u16::MAX)) as u16;
            let break_ticks = self
                .lv_ticks(caster, &UPROAR_V.projectile_break_duration, level)
                .max(1);
            let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

            if self.primal_beast.uproar_waves.len() >= MAX_UPROAR_WAVES {
                self.primal_beast.uproar_waves.remove(0);
            }
            self.primal_beast.uproar_waves.push(UproarScepterWave {
                owner: caster,
                team,
                stacks: stacks.min(u16::from(u8::MAX)) as u8,
                waves_left: waves.clamp(1, 8) as u8,
                next_wave_in: 1,
                delay_ticks: delay,
                projectiles_per_stack: per_stack.clamp(1, 6) as u8,
                distance,
                width,
                speed,
                damage,
                damage_amp_bp: amp,
                break_ticks,
            });
        }
    }

    fn uproar_stacks(&self, unit: Entity) -> u16 {
        self.modifiers
            .get(unit)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::UPROAR_STACKS,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0)
    }

    fn grant_uproar_stacks(&mut self, unit: Entity, delta: u16) {
        if delta == 0 || !self.alive(unit) || self.wears_illusion(unit) || self.broken(unit) {
            return;
        }
        let lvl = self.carried_level(unit, Ab::UPROAR);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1);
        let max_stacks = self.lv_int(unit, &UPROAR_V.stack_limit, idx).clamp(1, 20) as u16;
        let dur = self.lv_ticks(unit, &UPROAR_V.stack_duration, idx).max(1);
        let cur = self.uproar_stacks(unit);
        let next = cur.saturating_add(delta).min(max_stacks);
        self.remove_modifiers_where(unit, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::UPROAR_STACKS
        });
        self.apply_ability_mod(
            unit,
            Mk::Stacks {
                effect: Ef::UPROAR_STACKS,
                dispel: CoreDispel::No,
                stacks: next,
                max_stacks,
                per_stack: StatDelta::ZERO,
            },
            Some(unit),
            Ab::UPROAR,
            Some(dur),
        );
    }

    /// Passive Uproar stack accumulation when taking hero damage >= `damage_limit`.
    pub(crate) fn on_damage_primal_beast(&mut self, felt: &[crate::game::Landed]) {
        for hit in felt {
            if hit.amount <= 0 || hit.removal {
                continue;
            }
            let target = hit.target;
            let Some(attacker) = hit.source else {
                continue;
            };
            if attacker == target
                || !self.alive(target)
                || self.wears_illusion(target)
                || self.broken(target)
                || !self.is_hero(attacker)
            {
                continue;
            }
            let lvl = self.carried_level(target, Ab::UPROAR);
            if lvl == 0 {
                continue;
            }
            let idx = usize::from(lvl - 1);
            let limit = self.lv_int(target, &UPROAR_V.damage_limit, idx);
            if hit.amount < limit {
                continue;
            }
            self.grant_uproar_stacks(target, 1);
        }
    }

    /// D — Rock Throw (Shard): throws boulder to target point (min range 550, max 1800) dealing
    /// Physical AoE damage (`base_damage + str * damage_str_pct%`) + Stun, then splits into 2
    /// secondary rock fragments.
    pub(crate) fn cast_rock_throw(&mut self, caster: Entity, target: Target) -> bool {
        let Some((from, raw_to, side)) =
            self.validate_point_cast(caster, Ab::ROCK_THROW, target, None)
        else {
            return false;
        };
        let min_range = self.lv_int(caster, &ROCK_THROW_V.min_range, 0);
        let min_fixed = rules::units(min_range);
        // Dota 7.42a clamps short aim points outward to `min_range` rather than aborting.
        let to = if raw_to == from {
            let facing = self
                .transform
                .get(caster)
                .map_or(Angle::default(), |t| t.facing);
            point_ahead(from, facing, min_fixed)
        } else if from.within(raw_to, min_fixed) {
            point_along(from, raw_to, min_fixed)
        } else {
            raw_to
        };
        let dist_sq = from.distance_squared(to);
        let max_range = ROCK_THROW_DATA.cast_range.first().copied().unwrap_or(1800);
        let dist_units = (isqrt64(dist_sq) / i64::from(Fixed::ONE.raw)) as i32;
        let min_t = self.lv_ticks(caster, &ROCK_THROW_V.min_travel_time, 0);
        let max_t = self.lv_ticks(caster, &ROCK_THROW_V.max_travel_time, 0);
        let span = (max_range - min_range).max(1);
        let frac_num = (dist_units - min_range).clamp(0, span);
        let travel_ticks = (min_t
            + ((i64::from(max_t.saturating_sub(min_t)) * i64::from(frac_num)) / i64::from(span))
                as u32)
            .clamp(1, u32::from(u16::MAX)) as u16;

        let base_dmg = self.lv_int(caster, &ROCK_THROW_V.base_damage, 0);
        let str_pct = self.lv_int(caster, &ROCK_THROW_V.damage_str_pct, 0);
        let caster_str = self
            .stats
            .get(caster)
            .map_or(0, |s| s.attributes.strength.to_int());
        let damage = base_dmg + (caster_str * str_pct) / 100;
        let radius = self.lv_int(caster, &ROCK_THROW_V.impact_radius, 0);
        let stun_ticks = self.lv_ticks(caster, &ROCK_THROW_V.stun_duration, 0).max(1);
        let frag_dist = self.lv_int(caster, &ROCK_THROW_V.fragment_impact_distance, 0);
        let frag_radius = self.lv_int(caster, &ROCK_THROW_V.fragment_impact_radius, 0);
        let bounce_ticks = self
            .lv_ticks(caster, &ROCK_THROW_V.bounce_travel_time, 0)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Physical);

        if self.primal_beast.rocks.len() >= MAX_ROCK_THROWS {
            self.primal_beast.rocks.remove(0);
        }
        self.primal_beast.rocks.push(RockThrowFlight {
            owner: caster,
            team: side,
            origin: from,
            target: clamp_to_map(to),
            ticks_left: travel_ticks,
            radius,
            damage,
            damage_amp_bp: amp,
            stun_ticks,
            is_primary: true,
            fragment_dist: frag_dist,
            fragment_radius: frag_radius,
            bounce_ticks,
        });
        true
    }

    /// R — Pulverize channel start: grabs enemy unit (Linken's/Lotus, pierces BKB!) and slams
    /// them repeatedly for AoE Magical damage + mini-stuns + stacking bonus damage per hit.
    pub(crate) fn pulverize_start(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let level = level_of(self, caster, Ab::PULVERIZE);
        let victim = self
            .validate_unit_cast(caster, Ab::PULVERIZE, target, None, false)?
            .target;
        let dur = self
            .ability_duration(caster, Ab::PULVERIZE, (level + 1) as u8)
            .max(1);
        let interval = self
            .lv_ticks(caster, &PULVERIZE_V.interval, level)
            .clamp(1, u32::from(u16::MAX)) as u16;

        // When reflected by Lotus Orb, `reflect_ability_if_echo_shell` invokes `on_cast` directly
        // without starting an `ActionState::CastAbility` channel on the reflector. Apply a single
        // immediate slam + stun without pushing a leaked `PulverizeChannel` or disarming reflector.
        if self.item_wave_c.reflecting {
            self.grab_for_pulverize(caster, victim, u32::from(interval));
            self.ensure_stats(victim);
            self.pulverize_slam(caster, victim, level, 0);
            return plain(true);
        }

        self.apply_ability_mod(
            caster,
            Mk::state(Ef::PULVERIZE_SELF, ModFlags::NONE),
            Some(caster),
            Ab::PULVERIZE,
            Some(dur + 2),
        );
        self.grab_for_pulverize(caster, victim, dur + 2);
        self.ensure_stats(caster);
        self.ensure_stats(victim);

        self.primal_beast.pulverizes.retain(|p| p.caster != caster);
        if self.primal_beast.pulverizes.len() >= MAX_PULVERIZES {
            let evicted = self.primal_beast.pulverizes.remove(0);
            self.clear_pulverize_mods(evicted.caster, evicted.victim);
        }
        self.primal_beast.pulverizes.push(PulverizeChannel {
            caster,
            victim,
            level: level as u8,
            interval_ticks: interval,
            next_slam_in: interval,
            slam_count: 0,
        });
        plain(true)
    }

    fn grab_for_pulverize(&mut self, caster: Entity, victim: Entity, ticks: u32) {
        self.apply_ability_mod(
            victim,
            Mk::state(Ef::PULVERIZE_TARGET, ModFlags::NONE),
            Some(caster),
            Ab::PULVERIZE,
            Some(ticks),
        );
        if let Some(pos) = self.pos(caster) {
            self.move_pushed_unit(victim, pos);
        } else {
            self.forget_walk(victim);
        }
    }

    /// R — Pulverize per-tick channel hook: keeps victim grabbed and slams every `interval`.
    pub(crate) fn pulverize_during(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(idx) = self
            .primal_beast
            .pulverizes
            .iter()
            .position(|p| p.caster == caster)
        else {
            return false;
        };
        let victim = self.primal_beast.pulverizes[idx].victim;
        let still_held = self.alive(victim)
            && !self
                .stats
                .get(victim)
                .is_some_and(|s| s.out_of_world || s.invulnerable)
            && self.modifiers.get(victim).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == Ef::PULVERIZE_TARGET && h.source == Some(caster))
            });
        if !still_held {
            return false;
        }
        // Keep victim pulled onto Primal Beast's position.
        if let Some(pos) = self.pos(caster) {
            self.move_pushed_unit(victim, pos);
        }
        let slam = {
            let p = &mut self.primal_beast.pulverizes[idx];
            if p.next_slam_in <= 1 {
                p.next_slam_in = p.interval_ticks;
                let count = p.slam_count;
                p.slam_count = p.slam_count.saturating_add(1);
                Some((usize::from(p.level), count))
            } else {
                p.next_slam_in -= 1;
                None
            }
        };
        if let Some((lvl, slam_count)) = slam {
            self.pulverize_slam(caster, victim, lvl, slam_count);
        }
        true
    }

    /// R — Pulverize end (cancel or complete): releases victim and clears modifiers.
    pub(crate) fn pulverize_end(&mut self, caster: Entity, _target: Target) {
        if let Some(idx) = self
            .primal_beast
            .pulverizes
            .iter()
            .position(|p| p.caster == caster)
        {
            let p = self.primal_beast.pulverizes.remove(idx);
            self.clear_pulverize_mods(p.caster, p.victim);
        }
    }

    fn clear_pulverize_mods(&mut self, caster: Entity, victim: Entity) {
        self.remove_modifiers_where(caster, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::PULVERIZE_SELF
        });
        self.remove_modifiers_where(victim, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::PULVERIZE_TARGET && h.source == Some(caster)
        });
        self.ensure_stats(caster);
        self.ensure_stats(victim);
    }

    fn pulverize_slam(&mut self, caster: Entity, victim: Entity, level: usize, slam_count: u8) {
        let Some(center) = self.pos(victim).or_else(|| self.pos(caster)) else {
            return;
        };
        let radius = self.lv_int(caster, &PULVERIZE_V.splash_radius, level);
        let base_dmg = self.lv_int(caster, &PULVERIZE_V.damage, level);
        let bonus_per = self.lv_int(caster, &PULVERIZE_V.bonus_damage_per_hit, level);
        let dmg = base_dmg + i32::from(slam_count) * bonus_per;
        let ministun = self.lv_ticks(caster, &PULVERIZE_V.ministun, level).max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        let enemies =
            self.enemy_area_targets(caster, center, crate::game::Radius::aoe(radius), true);
        for enemy in enemies {
            self.push_spell_hit(Some(caster), Ab::PULVERIZE, enemy, dmg, Dk::Magical, amp);
            if enemy != victim && self.alive(enemy) {
                self.apply_ability_stat_mod(
                    enemy,
                    Mk::Stunned,
                    Some(caster),
                    Ab::PULVERIZE,
                    Some(ministun),
                );
            }
        }
    }

    /// Per-tick Primal Beast update: Onslaught, Trample, Uproar Scepter waves, Rock Throw, and
    /// Colossal innate.
    pub(crate) fn tick_primal_beast(&mut self) {
        self.tick_onslaughts();
        self.tick_tramples();
        self.tick_uproar_waves();
        self.tick_rock_throws();
        self.tick_colossal();
    }

    fn tick_onslaughts(&mut self) {
        if self.primal_beast.onslaughts.is_empty() {
            return;
        }
        let list = std::mem::take(&mut self.primal_beast.onslaughts);
        let mut kept = Vec::with_capacity(list.len());
        for mut o in list {
            if !self.alive(o.caster) || self.held(o.caster) || self.rooted(o.caster) {
                if o.phase == OnslaughtPhase::Rush {
                    self.settle_onslaught_landing(o.caster);
                }
                self.clear_onslaught_mods(o.caster);
                continue;
            }
            match o.phase {
                OnslaughtPhase::Windup => {
                    self.forget_walk(o.caster);
                    o.elapsed_ticks += 1;
                    let ready = o.elapsed_ticks >= o.max_windup_ticks;
                    let idx = kept.len();
                    kept.push(o);
                    if ready {
                        self.primal_beast.onslaughts = kept;
                        self.launch_onslaught_rush(idx);
                        kept = std::mem::take(&mut self.primal_beast.onslaughts);
                    }
                }
                OnslaughtPhase::Rush => {
                    if self.orders.get(o.caster).is_some_and(|ord| {
                        matches!(
                            ord.current,
                            crate::game::UnitOrder::Stand | crate::game::UnitOrder::Hold
                        )
                    }) {
                        self.settle_onslaught_landing(o.caster);
                        self.clear_onslaught_mods(o.caster);
                        continue;
                    }
                    if o.distance_left <= Fixed::ZERO {
                        self.clear_onslaught_mods(o.caster);
                        continue;
                    }
                    let Some(prev) = self.pos(o.caster) else {
                        self.clear_onslaught_mods(o.caster);
                        continue;
                    };
                    let step = o.speed_per_tick.min(o.distance_left).max(Fixed::EPSILON);
                    let next = clamp_to_map(Vec2 {
                        x: Fixed {
                            raw: prev.x.raw
                                + ((i64::from(o.dir.x.raw) * i64::from(step.raw))
                                    >> Fixed::FRAC_BITS) as i32,
                        },
                        y: Fixed {
                            raw: prev.y.raw
                                + ((i64::from(o.dir.y.raw) * i64::from(step.raw))
                                    >> Fixed::FRAC_BITS) as i32,
                        },
                    });
                    if let Some(t) = self.transform.get_mut(o.caster) {
                        t.step_to(next);
                    }
                    self.moved(o.caster, prev, next);
                    o.distance_left = (o.distance_left - step).max(Fixed::ZERO);

                    self.fell_trees_along(prev, next, o.knockback_radius, o.caster);

                    self.hit_onslaught_targets(&mut o, next);
                    if o.distance_left <= Fixed::ZERO {
                        self.settle_onslaught_landing(o.caster);
                        self.clear_onslaught_mods(o.caster);
                    } else {
                        kept.push(o);
                    }
                }
            }
        }
        self.primal_beast.onslaughts = kept;
    }

    /// Everyone the rush touches is knocked back, allies and enemies alike; only the enemies are
    /// damaged and stunned (7.38: the knockback radius is no AoE bonus's to widen).
    fn hit_onslaught_targets(&mut self, o: &mut OnslaughtState, next: Vec2) {
        let radius = Radius::fixed(o.knockback_radius);
        let Some(query) = self.area_query(o.caster, Allegiance::Both, next, radius, Pierce::Bkb)
        else {
            return;
        };
        for unit in self.area_targets(query) {
            if unit == o.caster || o.hit.contains(&unit) {
                continue;
            }
            o.hit.push(unit);
            let enemy = self.team.get(unit) != Some(&o.team);
            if enemy {
                self.push_spell_hit(
                    Some(o.caster),
                    Ab::ONSLAUGHT,
                    unit,
                    o.damage,
                    Dk::Physical,
                    o.damage_amp_bp,
                );
            }
            if !self.alive(unit) {
                continue;
            }
            if enemy {
                self.apply_ability_stat_mod(
                    unit,
                    Mk::state(Ef::STUNNED, ModFlags::STUNNED),
                    Some(o.caster),
                    Ab::ONSLAUGHT,
                    Some(o.stun_ticks),
                );
            }
            // Onslaught does not pierce debuff immunity: no knockback through it.
            if !self.blocks_instant_effect(unit, false) {
                self.push_unit_away(
                    o.caster,
                    unit,
                    Ab::ONSLAUGHT,
                    next,
                    o.knockback_dist,
                    o.knockback_ticks,
                );
            }
        }
    }

    fn tick_tramples(&mut self) {
        if self.primal_beast.tramples.is_empty() {
            return;
        }
        let tramples = std::mem::take(&mut self.primal_beast.tramples);
        let mut kept = Vec::with_capacity(tramples.len());
        for mut tr in tramples {
            if tr.remaining_ticks == 0 || !self.alive(tr.caster) {
                continue;
            }
            tr.remaining_ticks -= 1;
            let Some(pos) = self.pos(tr.caster) else {
                continue;
            };
            let d2 = (pos - tr.last_pos).length_squared();
            let moved = Fixed {
                raw: isqrt64(d2) as i32,
            };
            tr.last_pos = pos;
            // Trample is breakable (VPK 6989 `IsBreakable = 1`) and ignores single-tick teleport
            // jumps (> 400 units) so Blink/TP does not unleash an instant burst of stomps.
            let max_step = rules::units(400);
            if !self.broken(tr.caster) && moved <= max_step {
                tr.distance_accum += moved;

                let lvl = usize::from(tr.level);
                let step_dist =
                    rules::units(self.lv_int(tr.caster, &TRAMPLE_V.step_distance, lvl).max(1));
                while tr.distance_accum >= step_dist {
                    tr.distance_accum -= step_dist;
                    self.trample_stomp(tr.caster, lvl, pos);
                }
            }
            if tr.remaining_ticks > 0 {
                kept.push(tr);
            }
        }
        self.primal_beast.tramples = kept;
    }

    fn trample_stomp(&mut self, caster: Entity, level: usize, pos: Vec2) {
        let radius = self.lv_int(caster, &TRAMPLE_V.effect_radius, level);
        let base_dmg = self.lv_int(caster, &TRAMPLE_V.base_damage, level);
        let atk_pct = self.lv_int(caster, &TRAMPLE_V.attack_damage, level);
        let total_atk = self.stats.get(caster).map_or(0, |s| s.damage.max(0));
        let dmg = base_dmg + (total_atk * atk_pct) / 100;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let enemies = self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(radius), true);
        for enemy in enemies {
            self.push_spell_hit(Some(caster), Ab::TRAMPLE, enemy, dmg, Dk::Magical, amp);
        }
    }

    fn tick_uproar_waves(&mut self) {
        if self.primal_beast.uproar_waves.is_empty() {
            return;
        }
        let waves = std::mem::take(&mut self.primal_beast.uproar_waves);
        let mut kept = Vec::with_capacity(waves.len());
        for mut w in waves {
            if w.waves_left == 0 || !self.alive(w.owner) {
                continue;
            }
            if w.next_wave_in <= 1 {
                if let Some(origin) = self.pos(w.owner) {
                    let count = usize::from(w.stacks) * usize::from(w.projectiles_per_stack);
                    let break_mod = Mk::state(Ef::UPROAR_BREAK, ModFlags::NONE);
                    let uproar_lvl =
                        usize::from(self.carried_level(w.owner, Ab::UPROAR).max(1) - 1);
                    let splinter_deg = self.lv_int(w.owner, &UPROAR_V.splinter_angle, uproar_lvl);
                    let split_amount = self.lv_int(w.owner, &UPROAR_V.max_split_amount, uproar_lvl);
                    let split_dist = ((i64::from(w.speed) * i64::from(w.delay_ticks))
                        / i64::from(rules::TICKS_PER_SECOND))
                    .clamp(1, i64::from(w.distance.max(1)))
                        as i32;
                    let can_split =
                        split_amount >= 2 && splinter_deg > 0 && split_dist < w.distance;
                    let angle_brads = ((splinter_deg.max(0) as u32 * 65_536) / 360) as u16;
                    let radius = self.widened_units_of(w.owner, w.width);
                    let rem_dist = (w.distance - split_dist).max(1);
                    let launch_at = self.tick.saturating_add(u32::from(w.delay_ticks));
                    for i in 0..count {
                        let brads = ((i as u32 * 65_536) / (count.max(1) as u32)) as u16;
                        let dir = point_ahead(Vec2::ZERO, Angle { brads }, Fixed::ONE);
                        let mut spell = WaveSpell::magical(Ab::UPROAR, w.damage, w.damage_amp_bp);
                        spell.modifier = Some((break_mod, w.break_ticks));
                        let first_dist = if can_split {
                            split_dist
                        } else {
                            w.distance.max(1)
                        };
                        self.spawn_spell_wave(
                            w.owner,
                            (origin, origin + dir, w.team),
                            (first_dist, w.speed),
                            (radius, radius),
                            spell,
                            false,
                        );
                        if can_split {
                            let split_pos = clamp_to_map(point_ahead(
                                origin,
                                Angle { brads },
                                rules::units(split_dist),
                            ));
                            for offset in [
                                brads.wrapping_sub(angle_brads),
                                brads.wrapping_add(angle_brads),
                            ] {
                                let sdir =
                                    point_ahead(Vec2::ZERO, Angle { brads: offset }, Fixed::ONE);
                                let splinter = self.spawn_spell_wave(
                                    w.owner,
                                    (split_pos, split_pos + sdir, w.team),
                                    (rem_dist, w.speed),
                                    (radius, radius),
                                    spell,
                                    false,
                                );
                                if let Some(wave) = self.ground_wave.get_mut(splinter) {
                                    wave.launch_at = launch_at;
                                }
                            }
                        }
                    }
                }
                w.waves_left -= 1;
                w.next_wave_in = w.delay_ticks;
            } else {
                w.next_wave_in -= 1;
            }
            if w.waves_left > 0 {
                kept.push(w);
            }
        }
        self.primal_beast.uproar_waves = kept;
    }

    fn tick_rock_throws(&mut self) {
        if self.primal_beast.rocks.is_empty() {
            return;
        }
        let rocks = std::mem::take(&mut self.primal_beast.rocks);
        let mut kept = Vec::with_capacity(rocks.len());
        let mut fragments = Vec::new();
        for mut r in rocks {
            if r.ticks_left > 1 {
                r.ticks_left -= 1;
                kept.push(r);
                continue;
            }
            let enemies = self.enemy_area_targets(
                r.owner,
                r.target,
                crate::game::Radius::aoe(r.radius),
                true,
            );
            let mut hero_hits = 0u16;
            for enemy in enemies {
                if self.is_non_illusion_hero(enemy) {
                    hero_hits = hero_hits.saturating_add(1);
                }
                self.push_spell_hit(
                    Some(r.owner),
                    Ab::ROCK_THROW,
                    enemy,
                    r.damage,
                    Dk::Physical,
                    r.damage_amp_bp,
                );
                if self.alive(enemy) {
                    self.apply_ability_stat_mod(
                        enemy,
                        Mk::Stunned,
                        Some(r.owner),
                        Ab::ROCK_THROW,
                        Some(r.stun_ticks),
                    );
                }
            }
            if hero_hits > 0 {
                self.grant_uproar_stacks(r.owner, hero_hits.saturating_mul(2));
            }
            if r.is_primary && r.fragment_dist > 0 {
                let aim = facing_towards(r.origin, r.target);
                let dist = rules::units(r.fragment_dist);
                for offset in [0u16, 16_384, 49_152] {
                    let angle = Angle {
                        brads: aim.brads.wrapping_add(offset),
                    };
                    let frag_target = clamp_to_map(point_ahead(r.target, angle, dist));
                    fragments.push(RockThrowFlight {
                        owner: r.owner,
                        team: r.team,
                        origin: r.target,
                        target: frag_target,
                        ticks_left: r.bounce_ticks,
                        radius: r.fragment_radius,
                        damage: r.damage,
                        damage_amp_bp: r.damage_amp_bp,
                        stun_ticks: r.stun_ticks,
                        is_primary: false,
                        fragment_dist: 0,
                        fragment_radius: 0,
                        bounce_ticks: 0,
                    });
                }
            }
        }
        for f in fragments {
            if kept.len() < MAX_ROCK_THROWS {
                kept.push(f);
            }
        }
        self.primal_beast.rocks = kept;
    }

    fn tick_colossal(&mut self) {
        let candidates = self.snapshot_carrier(Carrier::Ability(Ab::COLOSSAL), self.backwards);
        for unit in candidates.iter().copied() {
            if !self.alive(unit)
                || self.wears_illusion(unit)
                || self.carried_level(unit, Ab::COLOSSAL) == 0
            {
                continue;
            }
            let prev_stacks = self.modifiers.get(unit).and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::COLOSSAL,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            });
            if self.broken(unit) {
                if prev_stacks.is_some() {
                    self.remove_stat_modifiers_where(unit, RemovalReason::Expired, |h| {
                        h.kind.effect_id() == Ef::COLOSSAL
                            || matches!(
                                h.kind,
                                Mk::StatBuff {
                                    effect: Ef::TRAMPLE,
                                    ..
                                }
                            )
                    });
                }
                continue;
            }
            let hp_thresh = self.lv_int(unit, &COLOSSAL_V.hp_per_threshold, 0).max(1);
            let max_hp = self.stats.get(unit).map_or(0, |s| s.max_hp.to_int());
            let base_stacks = (max_hp / hp_thresh).clamp(0, i32::from(u16::MAX)) as u16;
            let doubled = self.wears_effect(unit, Ef::TRAMPLE)
                && self.lv_int(unit, &COLOSSAL_V.trample_bonus, 0) > 0;
            let stacks = if doubled {
                base_stacks.saturating_mul(2)
            } else {
                base_stacks
            };
            self.apply_ability_mod(
                unit,
                Mk::Stacks {
                    effect: Ef::COLOSSAL,
                    dispel: CoreDispel::No,
                    stacks,
                    max_stacks: u16::MAX,
                    per_stack: StatDelta::ZERO,
                },
                Some(unit),
                Ab::COLOSSAL,
                Some(2),
            );
            let had_extra = self.modifiers.get(unit).is_some_and(|m| {
                m.active().any(|h| {
                    matches!(
                        h.kind,
                        Mk::StatBuff {
                            effect: Ef::TRAMPLE,
                            ..
                        }
                    )
                })
            });
            if doubled {
                // Doubling Colossal stacks doubles AoE% and per-threshold SR; add the extra
                // multiplicative SlowResistPct so total SR matches 2x (base + per_stack * s).
                let base_sr = COLOSSAL_V.base_slow_resist.at(0).0;
                let per_sr = COLOSSAL_V.slow_resistance_per_threshold.at(0).0;
                let sr_orig_bp = ((base_sr + i32::from(base_stacks) * per_sr) / 10).clamp(0, 9900);
                let sr_target_bp = (sr_orig_bp * 2).clamp(0, 9900);
                let sr_from_stacks_bp =
                    ((base_sr + i32::from(stacks) * per_sr) / 10).clamp(0, 9900);
                let keep_from_stacks = (rules::NOMINAL_BP - sr_from_stacks_bp).max(1);
                let keep_target = (rules::NOMINAL_BP - sr_target_bp).max(0);
                let extra_bp = rules::NOMINAL_BP
                    - (i64::from(rules::NOMINAL_BP) * i64::from(keep_target)
                        / i64::from(keep_from_stacks)) as i32;
                let extra_pct = ((extra_bp + 50) / 100).clamp(0, 99);
                if extra_pct > 0 {
                    let buff = crate::game::StatBuff {
                        effect: Ef::TRAMPLE,
                        buff: Buff::flat(&[(Stat::SlowResistPct, extra_pct)]),
                        undispellable: true,
                    };
                    self.apply_ability_mod(unit, buff, Some(unit), Ab::COLOSSAL, Some(2));
                }
            } else if had_extra {
                self.remove_modifiers_where(unit, RemovalReason::Expired, |h| {
                    matches!(
                        h.kind,
                        Mk::StatBuff {
                            effect: Ef::TRAMPLE,
                            ..
                        }
                    )
                });
            }
            if prev_stacks != Some(stacks) || doubled != had_extra {
                self.ensure_stats(unit);
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    /// Clean teardown of all Primal Beast state on death, reincarnation, or ResetHero.
    pub(crate) fn teardown_primal_beast(&mut self, entity: Entity, full: bool) {
        self.primal_beast.onslaughts.retain(|o| o.caster != entity);
        self.primal_beast.tramples.retain(|t| t.caster != entity);
        self.primal_beast.uproar_waves.retain(|w| w.owner != entity);
        if full {
            self.primal_beast.rocks.retain(|r| r.owner != entity);
        }
        let removed_pulvs: Vec<PulverizeChannel> = self
            .primal_beast
            .pulverizes
            .iter()
            .filter(|p| p.caster == entity || p.victim == entity)
            .cloned()
            .collect();
        self.primal_beast
            .pulverizes
            .retain(|p| p.caster != entity && p.victim != entity);
        for p in removed_pulvs {
            self.clear_pulverize_mods(p.caster, p.victim);
        }
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::ONSLAUGHT_WINDUP
                    | Ef::ONSLAUGHT_RUSH
                    | Ef::TRAMPLE
                    | Ef::UPROAR_STACKS
                    | Ef::UPROAR_ROAR
                    | Ef::PULVERIZE_SELF
                    | Ef::PULVERIZE_TARGET
                    | Ef::COLOSSAL
            )
        });
    }
}

/// Onslaught rush suppresses ordinary walking speed to Dota's `0.001` positive floor.
pub(super) fn onslaught_locks_move_speed(modifiers: Option<&crate::game::Modifiers>) -> bool {
    modifiers.is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::ONSLAUGHT_RUSH))
}
