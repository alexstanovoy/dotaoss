use dotaoss_core::heroes::primal_beast::data::{
    PRIMAL_BEAST_COLOSSAL_V as COLOSSAL_V, PRIMAL_BEAST_ONSLAUGHT_V as ONSLAUGHT_V,
    PRIMAL_BEAST_PULVERIZE_V as PULVERIZE_V, PRIMAL_BEAST_ROCK_THROW_V as ROCK_THROW_V,
    PRIMAL_BEAST_TRAMPLE_V as TRAMPLE_V, PRIMAL_BEAST_UPROAR_V as UPROAR_V,
};
use dotaoss_core::heroes::primal_beast::{ROCK_FRAGMENT_HEADINGS, ROCK_THROW_DATA};
use dotaoss_core::{
    Buff, Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, Stat, StatDelta,
    clamp_to_map, facing_towards, isqrt64, point_ahead, point_along, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::systems::cadence::period_of;
use dotaoss_sim::game::systems::cast_helpers::unit_direction;
use dotaoss_sim::game::{
    Allegiance, CastCx, CastResult, CooldownAdjust, MAX_ONSLAUGHTS, MAX_PULVERIZES,
    MAX_ROCK_THROWS, MAX_TRAMPLES, MAX_UPROAR_WAVES, Modifier, OnslaughtPhase, OnslaughtState,
    Pierce, PulverizeChannel, Radius, RemovalReason, RockThrowFlight, TrampleState,
    UproarScepterWave, WENT_OFF, WaveSpell, World, level_of, plain, push_bounded, retain_state,
};

#[dotaoss_derive::kit(PrimalBeastKit)]
impl World {
    fn settle_onslaught_landing(&mut self, caster: Entity) {
        if let Some(pos) = self.pos(caster) {
            let landed = self.settle_landing_for(caster, pos).at;
            if let Some(t) = self.transform.get_mut(caster) {
                t.step_to(landed);
            }
            self.forget_walk(caster);
        }
    }

    /// Q — Onslaught: channels charge-up up to `chargeup_time`, then rushes forward destroying
    /// trees, dealing Physical damage, knocking back, and stunning enemies along the path.
    pub fn cast_onslaught(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let (from, to, side) = self.validate_point_cast(caster, Ab::ONSLAUGHT, target, Some(0))?;
        if self.rooted(caster) || self.leashed(caster) {
            return None;
        }
        let fallback = self.facing_of(caster);
        let aim_facing = if to == from {
            fallback
        } else {
            facing_towards(from, to)
        };
        if let Some(t) = self.transform.get_mut(caster) {
            t.facing = aim_facing;
        }
        let dir = unit_direction(from, to, aim_facing);
        let max_windup = self
            .lv_ticks(caster, &ONSLAUGHT_V.chargeup_time, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let max_charge = self
            .lv_ticks(caster, &ONSLAUGHT_V.max_charge_time, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let kb_radius = self.lv_int(caster, &ONSLAUGHT_V.knockback_radius, level);
        let kb_dist = self.lv_int(caster, &ONSLAUGHT_V.knockback_distance, level);
        let kb_ticks = self
            .lv_ticks(caster, &ONSLAUGHT_V.knockback_duration, level)
            .max(dotaoss_data::measured::ONSLAUGHT_KNOCKBACK_TICKS);
        let damage = self.lv_int(caster, &ONSLAUGHT_V.knockback_damage, level);
        let stun_ticks = self
            .lv_ticks(caster, &ONSLAUGHT_V.stun_duration, level)
            .max(1);

        self.begin_onslaught_windup(caster, max_windup);
        self.primal_beast.onslaughts.push(OnslaughtState {
            caster,
            team: side,
            level: level as u8,
            phase: OnslaughtPhase::Windup,
            dir,
            last_pos: from,
            elapsed_ticks: 0,
            max_windup_ticks: max_windup,
            max_charge_ticks: max_charge,
            rush_ticks_left: 0,
            knockback_radius: kb_radius,
            knockback_dist: kb_dist,
            knockback_ticks: kb_ticks,
            damage,
            stun_ticks,
            hit: Vec::new(),
        });
        WENT_OFF
    }

    fn begin_onslaught_windup(&mut self, caster: Entity, max_windup: u16) {
        self.end_onslaught_of(caster);
        if self.primal_beast.onslaughts.len() >= MAX_ONSLAUGHTS {
            let evicted = self.primal_beast.onslaughts.remove(0);
            self.clear_onslaught_mods(evicted.caster);
        }
        self.lay_mod(
            caster,
            Mk::state(Ef::ONSLAUGHT_WINDUP, ModFlags::NONE),
            caster,
            Ab::ONSLAUGHT,
            u32::from(max_windup) + 2,
        );
        self.forget_walk(caster);
        self.ensure_stats(caster);
    }

    /// F — Onslaught Release (`primal_beast_onslaught_release`): launches the rush early during
    /// windup, or stops an active rush.
    pub fn cast_onslaught_release(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let idx = self
            .primal_beast
            .onslaughts
            .iter()
            .position(|o| o.caster == caster)?;
        let phase = self.primal_beast.onslaughts[idx].phase;
        match phase {
            OnslaughtPhase::Windup => {
                self.launch_onslaught_rush(idx, false);
                WENT_OFF
            }
            OnslaughtPhase::Rush => {
                let removed = self.primal_beast.onslaughts.remove(idx);
                self.clear_onslaught_push(removed.caster);
                self.clear_onslaught_mods(removed.caster);
                self.settle_onslaught_landing(removed.caster);
                WENT_OFF
            }
        }
    }

    fn clear_onslaught_push(&mut self, caster: Entity) {
        if self
            .push
            .get(caster)
            .is_some_and(|p| p.inflictor == Inflictor::Ability(Ab::ONSLAUGHT))
        {
            self.push.remove(caster);
        }
    }

    fn start_onslaught_push(
        &mut self,
        caster: Entity,
        lvl: usize,
        from: Vec2,
        began: u32,
        lasts: u32,
    ) {
        let speed = self.lv_int(caster, &ONSLAUGHT_V.charge_speed, lvl).max(1);
        let turn_deg = self
            .lv_int(caster, &ONSLAUGHT_V.movement_turn_rate, lvl)
            .max(1);
        let turn_brads =
            ((turn_deg * 65_536) / (360 * rules::TICKS_PER_SECOND as i32)).max(1) as u16;
        let push = self
            .push_from(
                caster,
                Inflictor::Ability(Ab::ONSLAUGHT),
                [from, from],
                rules::units(speed),
            )
            .steered(None, Angle { brads: turn_brads }, began, lasts);
        self.start_forced_motion(caster, push);
    }

    fn launch_onslaught_rush(&mut self, idx: usize, started_in_effects: bool) {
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
        let speed = self.lv_int(caster, &ONSLAUGHT_V.charge_speed, lvl).max(1);
        let lasts = ((i64::from(dist) * i64::from(rules::TICKS_PER_SECOND) + i64::from(speed) / 2)
            / i64::from(speed))
        .max(1) as u32;
        let began = if started_in_effects {
            self.tick.saturating_sub(1)
        } else {
            self.tick
        };
        let from = self.pos(caster).unwrap_or(Vec2::ZERO);

        let o = &mut self.primal_beast.onslaughts[idx];
        o.phase = OnslaughtPhase::Rush;
        o.last_pos = from;
        o.rush_ticks_left = lasts.min(u32::from(u16::MAX)) as u16;

        self.remove_effect(caster, RemovalReason::Consumed, Ef::ONSLAUGHT_WINDUP);
        self.set_order(caster, dotaoss_sim::game::UnitOrder::Idle);
        self.start_onslaught_push(caster, lvl, from, began, lasts);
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
        self.clear_onslaught_push(caster);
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
    pub fn cast_trample(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let pos = self.pos(caster)?;
        let dur = self
            .lv_ticks(caster, &TRAMPLE_V.duration, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let unslowable = self.lv_int(caster, &TRAMPLE_V.unslowable, level) > 0;
        let flags = if unslowable {
            ModFlags::UNSLOWABLE
        } else {
            ModFlags::NONE
        };
        self.lay_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::TRAMPLE,
                self.laid_stat(Ef::TRAMPLE, caster, level).delta,
                flags,
            ),
            caster,
            Ab::TRAMPLE,
            u32::from(dur),
        );

        self.primal_beast.tramples.retain(|t| t.caster != caster);
        push_bounded(
            &mut self.primal_beast.tramples,
            MAX_TRAMPLES,
            TrampleState {
                caster,
                level: level as u8,
                last_pos: pos,
                distance_accum: Fixed::ZERO,
                remaining_ticks: dur,
            },
        );
        // The first stomp comes with the cast, before a step is taken.
        self.trample_stomp(caster, level, pos);
        WENT_OFF
    }

    /// E — Uproar active roar: consumes accumulated Uproar stacks for bonus attack damage, armor,
    /// AoE enemy slow, optional L20 basic dispel, and Scepter breaking projectile waves.
    pub fn cast_uproar(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let stacks = self.stacks_of(caster, Ef::UPROAR_STACKS);
        if stacks == 0 {
            return None;
        }
        self.remove_effect(caster, RemovalReason::Consumed, Ef::UPROAR_STACKS);

        let should_dispel = self.lv_int(caster, &UPROAR_V.should_dispell, level) > 0;
        if should_dispel {
            self.dispel(
                caster,
                dotaoss_sim::game::Dispel::Debuffs,
                dotaoss_sim::game::DispelPower::Basic,
            );
        }

        let roar_ticks = self.lv_ticks(caster, &UPROAR_V.roar_duration, level).max(1);

        self.lay_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::UPROAR_ROAR,
                self.uproar_stat(Ef::UPROAR_ROAR, caster, level, stacks),
                ModFlags::NONE,
            ),
            caster,
            Ab::UPROAR,
            roar_ticks,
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
                self.enemy_area_targets(caster, pos, dotaoss_sim::game::Radius::aoe(radius), true);
            for victim in victims {
                self.lay_stat_mod(
                    victim,
                    Mk::stat_mod(Ef::UPROAR_SLOW, slow, ModFlags::NONE),
                    caster,
                    Ab::UPROAR,
                    slow_ticks,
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
                .unwrap_or(dotaoss_proto::Team::Radiant);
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

            push_bounded(
                &mut self.primal_beast.uproar_waves,
                MAX_UPROAR_WAVES,
                UproarScepterWave {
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
                    break_ticks,
                },
            );
        }
    }

    fn grant_uproar_stacks(&mut self, unit: Entity, delta: u16) {
        if delta == 0
            || !self.alive(unit)
            || self.wears_illusion(unit)
            || !self.passive_active(unit, Ab::UPROAR)
            || self.has_effect(unit, Ef::UPROAR_ROAR)
        {
            return;
        }
        let lvl = self.carried_level(unit, Ab::UPROAR);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1);
        let max_stacks = self.lv_int(unit, &UPROAR_V.stack_limit, idx).clamp(1, 20) as u16;
        let dur = self.lv_ticks(unit, &UPROAR_V.stack_duration, idx).max(1);
        let cur = self.stacks_of(unit, Ef::UPROAR_STACKS);
        let next = cur.saturating_add(delta).min(max_stacks);
        self.remove_effect(unit, RemovalReason::Replaced, Ef::UPROAR_STACKS);
        self.lay_mod(
            unit,
            Mk::stacks_mod(
                Ef::UPROAR_STACKS,
                CoreDispel::No,
                next,
                max_stacks,
                StatDelta::ZERO,
            ),
            unit,
            Ab::UPROAR,
            dur,
        );
    }

    /// Passive Uproar stack accumulation when taking hero damage >= `damage_limit`.
    #[inline(never)]
    pub fn on_damage_primal_beast(&mut self, felt: &[dotaoss_sim::game::Landed]) {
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
                || !self.passive_active(target, Ab::UPROAR)
                || !self.is_player_owned_unit(attacker)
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
    pub fn cast_rock_throw(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let (from, raw_to, side) = self.point_aimed(cast)?;
        let min_range = self.lv_int(caster, &ROCK_THROW_V.min_range, 0);
        let min_fixed = rules::units(min_range);
        // Dota 7.42a clamps short aim points outward to `min_range` rather than aborting.
        let to = if raw_to == from {
            let facing = self.facing_of(caster);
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
        let radius = self.lv_int(caster, &ROCK_THROW_V.impact_radius, 0);
        let stun_ticks = self.lv_ticks(caster, &ROCK_THROW_V.stun_duration, 0).max(1);
        let frag_dist = self.lv_int(caster, &ROCK_THROW_V.fragment_impact_distance, 0);
        let frag_radius = self.lv_int(caster, &ROCK_THROW_V.fragment_impact_radius, 0);
        let bounce_ticks = self
            .lv_ticks(caster, &ROCK_THROW_V.bounce_travel_time, 0)
            .clamp(1, u32::from(u16::MAX)) as u16;

        push_bounded(
            &mut self.primal_beast.rocks,
            MAX_ROCK_THROWS,
            RockThrowFlight {
                owner: caster,
                team: side,
                origin: from,
                target: clamp_to_map(to),
                ticks_left: travel_ticks,
                radius,
                base_damage: base_dmg,
                str_pct,
                stun_ticks,
                is_primary: true,
                fragment_dist: frag_dist,
                fragment_radius: frag_radius,
                bounce_ticks,
            },
        );
        WENT_OFF
    }

    /// R — Pulverize channel start: grabs enemy unit (Linken's/Lotus, pierces BKB!) and slams
    /// them repeatedly for AoE Magical damage + mini-stuns + stacking bonus damage per hit.
    pub fn pulverize_start(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let level = level_of(self, caster, Ab::PULVERIZE);
        let victim = self.unit_aimed(cast)?.target;
        let dur = self
            .ability_duration(caster, Ab::PULVERIZE, (level + 1) as u8)
            .max(1);
        let interval = self
            .lv_ticks(caster, &PULVERIZE_V.interval, level)
            .clamp(1, u32::from(u16::MAX)) as u16;

        // When reflected by Lotus Orb, `reflect_ability_if_echo_shell` invokes `on_cast` directly
        // without starting an `ActionState::CastAbility` channel on the reflector. Apply a single
        // immediate slam + stun without pushing a leaked `PulverizeChannel` or disarming reflector.
        if self.is_reflecting_cast() {
            self.grab_for_pulverize(caster, victim, u32::from(interval));
            self.ensure_stats(victim);
            self.pulverize_slam(caster, victim, level, 0);
            return plain(true);
        }

        self.lay_mod(
            caster,
            Mk::state(Ef::PULVERIZE_SELF, ModFlags::NONE),
            caster,
            Ab::PULVERIZE,
            dur + 2,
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
            period: period_of(interval),
            next_slam_in: interval,
            slam_count: 0,
        });
        plain(true)
    }

    /// Holds `victim` for the whole of the channel: status resistance shortens neither.
    fn grab_for_pulverize(&mut self, caster: Entity, victim: Entity, ticks: u32) {
        let grab = Mk::state(Ef::PULVERIZE_TARGET, ModFlags::NONE);
        self.apply_modifier(
            dotaoss_sim::game::systems::modifiers::ApplyCtx::fixed(victim),
            Modifier::from_delta(
                grab,
                Some(caster),
                Some(Inflictor::Ability(Ab::PULVERIZE)),
                Some(ticks),
            ),
        );
        if let Some(pos) = self.pos(caster) {
            self.move_pushed_unit(victim, pos);
        } else {
            self.forget_walk(victim);
        }
    }

    /// R — Pulverize per-tick channel hook: keeps victim grabbed and slams every `interval`.
    pub fn pulverize_during(&mut self, caster: Entity, _target: Target) -> bool {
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
                p.next_slam_in = p.period.nearest_ticks();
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

    /// R — Pulverize cut short (cancel/interrupt): sets victim down in front of Primal Beast and
    /// clears modifiers.
    pub fn pulverize_end(&mut self, caster: Entity, _target: Target) {
        self.finish_pulverize(caster, true);
    }

    /// R — Pulverize completion: clears modifiers and releases victim where held.
    pub fn pulverize_complete(&mut self, caster: Entity, _target: Target) {
        self.finish_pulverize(caster, false);
    }

    fn finish_pulverize(&mut self, caster: Entity, cut_short: bool) {
        if let Some(idx) = self
            .primal_beast
            .pulverizes
            .iter()
            .position(|p| p.caster == caster)
        {
            let p = self.primal_beast.pulverizes.remove(idx);
            self.clear_pulverize_mods(p.caster, p.victim);
            if cut_short
                && self.alive(p.victim)
                && let Some(caster_pos) = self.pos(p.caster)
            {
                let drop_dist =
                    self.lv_int(p.caster, &PULVERIZE_V.cast_range, usize::from(p.level));
                let aim = clamp_to_map(point_ahead(
                    caster_pos,
                    self.facing_of(p.caster),
                    rules::units(drop_dist),
                ));
                let landed = self.settle_landing_for(p.victim, aim).at;
                self.move_pushed_unit(p.victim, landed);
            }
        }
    }

    fn clear_pulverize_mods(&mut self, caster: Entity, victim: Entity) {
        self.remove_effect(caster, RemovalReason::Teardown, Ef::PULVERIZE_SELF);
        self.remove_modifiers_where(victim, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::PULVERIZE_TARGET && h.source == Some(caster)
        });
        self.ensure_stats(caster);
        self.ensure_stats(victim);
        if self.alive(victim)
            && let Some(at) = self.pos(victim)
        {
            self.land_forced_move(victim, at);
        }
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

        let enemies =
            self.enemy_area_targets(caster, center, dotaoss_sim::game::Radius::aoe(radius), true);
        for enemy in enemies {
            self.magic_hit(caster, Ab::PULVERIZE, enemy, dmg);
            if enemy != victim && self.alive(enemy) {
                self.lay_stat_mod(enemy, Mk::Stunned, caster, Ab::PULVERIZE, ministun);
            }
        }
    }

    /// Per-tick Primal Beast update: Onslaught, Trample, Uproar Scepter waves, Rock Throw, and
    /// Colossal innate.
    #[inline(never)]
    pub fn tick_primal_beast(&mut self) {
        self.tick_onslaughts();
        self.tick_tramples();
        self.tick_uproar_waves();
        self.tick_rock_throws();
        self.tick_colossal();
    }

    fn steer_onslaught_windup(&mut self, o: &mut OnslaughtState) {
        let Some(dotaoss_sim::game::UnitOrder::Move { pos }) =
            self.orders.get(o.caster).map(|ord| ord.current)
        else {
            return;
        };
        let Some(at) = self.pos(o.caster).filter(|&at| pos != at) else {
            return;
        };
        let rate = self
            .lv_int(o.caster, &ONSLAUGHT_V.turn_rate, usize::from(o.level))
            .max(1);
        let brads = ((rate * 65_536) / (360 * rules::TICKS_PER_SECOND as i32)).max(1) as u16;
        let current = self.facing_of(o.caster);
        let next = dotaoss_core::turn_towards(current, facing_towards(at, pos), brads);
        if let Some(t) = self.transform.get_mut(o.caster) {
            t.facing = next;
        }
        o.dir = point_ahead(Vec2::ZERO, next, Fixed::ONE);
    }

    fn tick_onslaughts(&mut self) {
        if self.primal_beast.onslaughts.is_empty() {
            return;
        }
        let list = std::mem::take(&mut self.primal_beast.onslaughts);
        let mut kept = Vec::with_capacity(list.len());
        for mut o in list {
            if !self.alive(o.caster) || self.held(o.caster) || self.rooted(o.caster) {
                self.clear_onslaught_mods(o.caster);
                if o.phase == OnslaughtPhase::Rush {
                    self.clear_onslaught_push(o.caster);
                    self.settle_onslaught_landing(o.caster);
                }
                continue;
            }
            match o.phase {
                OnslaughtPhase::Windup => {
                    self.forget_walk(o.caster);
                    self.steer_onslaught_windup(&mut o);
                    o.elapsed_ticks += 1;
                    let ready = o.elapsed_ticks >= o.max_windup_ticks;
                    let idx = kept.len();
                    kept.push(o);
                    if ready {
                        self.primal_beast.onslaughts = kept;
                        self.launch_onslaught_rush(idx, true);
                        kept = std::mem::take(&mut self.primal_beast.onslaughts);
                    }
                }
                OnslaughtPhase::Rush => {
                    if self.step_onslaught_rush(&mut o) {
                        kept.push(o);
                    }
                }
            }
        }
        self.primal_beast.onslaughts = kept;
    }

    fn step_onslaught_rush(&mut self, o: &mut OnslaughtState) -> bool {
        if self.orders.get(o.caster).is_some_and(|ord| {
            matches!(
                ord.current,
                dotaoss_sim::game::UnitOrder::Stand | dotaoss_sim::game::UnitOrder::Hold
            )
        }) {
            self.clear_onslaught_push(o.caster);
            self.clear_onslaught_mods(o.caster);
            self.settle_onslaught_landing(o.caster);
            return false;
        }
        if let Some(cur) = self.pos(o.caster)
            && cur != o.last_pos
        {
            self.moved(o.caster, o.last_pos, cur);
            self.fell_trees_along(o.last_pos, cur, o.knockback_radius, o.caster);
            self.hit_onslaught_targets(o, cur);
            o.last_pos = cur;
        }
        match self.push.get(o.caster).copied() {
            Some(p) if p.inflictor == Inflictor::Ability(Ab::ONSLAUGHT) => {
                o.rush_ticks_left = p
                    .began
                    .saturating_add(p.lasts)
                    .saturating_sub(self.tick)
                    .min(u32::from(u16::MAX)) as u16;
                true
            }
            Some(p) if p.kind == dotaoss_sim::game::PushKind::Displace => true,
            Some(_) => {
                self.clear_onslaught_mods(o.caster);
                false
            }
            None if o.rush_ticks_left > 0 => {
                let from = self.pos(o.caster).unwrap_or(o.last_pos);
                let lasts = u32::from(o.rush_ticks_left);
                self.start_onslaught_push(
                    o.caster,
                    usize::from(o.level),
                    from,
                    self.tick.saturating_sub(1),
                    lasts,
                );
                o.rush_ticks_left = o.rush_ticks_left.saturating_sub(1);
                true
            }
            None => {
                self.clear_onslaught_mods(o.caster);
                self.settle_onslaught_landing(o.caster);
                false
            }
        }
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
                self.push_spell_hit(Some(o.caster), Ab::ONSLAUGHT, unit, o.damage, Dk::Physical);
            }
            if !self.alive(unit) {
                continue;
            }
            if enemy {
                self.lay_stat_mod(
                    unit,
                    Mk::state(Ef::STUNNED, ModFlags::STUNNED),
                    o.caster,
                    Ab::ONSLAUGHT,
                    o.stun_ticks,
                );
            }
            // Onslaught does not pierce debuff immunity: no knockback through it.
            if !self.blocks_instant_effect(unit, false) {
                self.push_onslaught_victim(
                    o.caster,
                    unit,
                    next,
                    o.knockback_dist,
                    o.knockback_ticks,
                );
            }
        }
    }

    fn push_onslaught_victim(
        &mut self,
        source: Entity,
        victim: Entity,
        from: Vec2,
        distance: i32,
        duration_ticks: u32,
    ) {
        if distance <= 0
            || duration_ticks == 0
            || self.stats.get(victim).is_some_and(|s| s.forced_move_immune)
        {
            return;
        }
        self.interrupt_marci_motion(victim);
        let Some(vpos) = self.pos(victim) else {
            return;
        };
        let facing = if vpos == from {
            self.facing_of(source)
        } else {
            facing_towards(from, vpos)
        };
        let aim = dotaoss_core::clamp_to_map(point_ahead(vpos, facing, rules::units(distance)));
        let speed = rules::units(
            (i64::from(distance) * i64::from(rules::TICKS_PER_SECOND) / i64::from(duration_ticks))
                .max(1) as i32,
        );
        let mut push = self
            .push_from(
                source,
                Inflictor::Ability(Ab::ONSLAUGHT),
                [vpos, aim],
                speed,
            )
            .with_clock(self.tick.saturating_sub(1), duration_ticks);
        push.kind = dotaoss_sim::game::PushKind::Displace;
        self.start_forced_motion(victim, push);
    }

    fn tick_tramples(&mut self) {
        retain_state!(self.primal_beast.tramples, |tr| {
            if tr.remaining_ticks == 0 || !self.alive(tr.caster) {
                return false;
            }
            tr.remaining_ticks -= 1;
            let Some(pos) = self.pos(tr.caster) else {
                return false;
            };
            let d2 = (pos - tr.last_pos).length_squared();
            let moved = Fixed {
                raw: isqrt64(d2) as i32,
            };
            tr.last_pos = pos;
            // Only ground Primal Beast covers itself counts: not where something pushes it, nor a
            // teleport (a step of over 400 units), which would unleash a burst of stomps.
            let max_step = rules::units(400);
            let stomping = self.passive_active(tr.caster, Ab::TRAMPLE);
            if stomping
                && moved <= max_step
                && (!self.has_forced_motion(tr.caster) || self.is_onslaught_active(tr.caster))
            {
                tr.distance_accum += moved;

                let lvl = usize::from(tr.level);
                let step_dist =
                    rules::units(self.lv_int(tr.caster, &TRAMPLE_V.step_distance, lvl).max(1));
                while tr.distance_accum >= step_dist {
                    tr.distance_accum -= step_dist;
                    self.trample_stomp(tr.caster, lvl, pos);
                }
            }
            tr.remaining_ticks > 0
        });
    }

    fn trample_stomp(&mut self, caster: Entity, level: usize, pos: Vec2) {
        let radius = self.lv_int(caster, &TRAMPLE_V.effect_radius, level);
        let base_dmg = self.lv_int(caster, &TRAMPLE_V.base_damage, level);
        let atk_pct = self.lv_int(caster, &TRAMPLE_V.attack_damage, level);
        let total_atk = self
            .stats
            .get(caster)
            .map_or(0, |s| (s.damage + s.damage_spread / 2).max(0));
        let dmg = base_dmg + (total_atk * atk_pct) / 100;
        let enemies =
            self.enemy_area_targets(caster, pos, dotaoss_sim::game::Radius::aoe(radius), true);
        for enemy in enemies {
            self.magic_hit(caster, Ab::TRAMPLE, enemy, dmg);
        }
    }

    fn tick_uproar_waves(&mut self) {
        retain_state!(self.primal_beast.uproar_waves, |w| {
            if w.waves_left == 0 || !self.alive(w.owner) {
                return false;
            }
            if w.next_wave_in <= 1 {
                if let Some(origin) = self.pos(w.owner) {
                    let count = usize::from(w.stacks) * usize::from(w.projectiles_per_stack);
                    let break_mod = Mk::Broken.into();
                    let uproar_lvl =
                        dotaoss_core::Rank::learned(self.carried_level(w.owner, Ab::UPROAR))
                            .map_or(0, dotaoss_core::Rank::index);
                    let splinter_deg = self.lv_int(w.owner, &UPROAR_V.splinter_angle, uproar_lvl);
                    let split_amount = self.lv_int(w.owner, &UPROAR_V.max_split_amount, uproar_lvl);
                    let split_dist = ((i64::from(w.speed) * i64::from(w.delay_ticks))
                        / i64::from(rules::TICKS_PER_SECOND))
                    .clamp(1, i64::from(w.distance.max(1)))
                        as i32;
                    let can_split =
                        split_amount >= 2 && splinter_deg > 0 && split_dist < w.distance;
                    let angle_brads = ((splinter_deg.max(0) as u32 * 65_536) / 360) as u16;
                    let radius = self.ability_reach_units(w.owner, Ab::UPROAR, w.width);
                    let rem_dist = (w.distance - split_dist).max(1);
                    let launch_at = self.tick.saturating_add(u32::from(w.delay_ticks));
                    for i in 0..count {
                        let brads = ((i as u32 * 65_536) / (count.max(1) as u32)) as u16;
                        let dir = point_ahead(Vec2::ZERO, Angle { brads }, Fixed::ONE);
                        let mut spell = WaveSpell::magical(Ab::UPROAR, w.damage);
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
            w.waves_left > 0
        });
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
            let caster_str = self
                .stats
                .get(r.owner)
                .map_or(0, |s| s.attributes.strength.to_int());
            let damage = r.base_damage + (caster_str * r.str_pct) / 100;
            let enemies = self.enemy_area_targets(
                r.owner,
                r.target,
                dotaoss_sim::game::Radius::aoe(r.radius),
                true,
            );
            let mut hero_hits = 0u16;
            for enemy in enemies {
                if self.is_non_illusion_hero(enemy) {
                    hero_hits = hero_hits.saturating_add(1);
                }
                self.push_spell_hit(Some(r.owner), Ab::ROCK_THROW, enemy, damage, Dk::Physical);
                if self.alive(enemy) {
                    self.lay_stat_mod(enemy, Mk::Stunned, r.owner, Ab::ROCK_THROW, r.stun_ticks);
                }
            }
            self.grant_uproar_stacks(r.owner, hero_hits);
            if r.is_primary && r.fragment_dist > 0 {
                let aim = facing_towards(r.origin, r.target);
                let dist = rules::units(r.fragment_dist);
                for offset in ROCK_FRAGMENT_HEADINGS {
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
                        base_damage: r.base_damage,
                        str_pct: r.str_pct,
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
            // Dota 7.42a: despite KV `IsBreakable=1`, live Break (Viper Strike, Silver Edge) does
            // not disable Colossal's slow resistance or stacks.
            let hp_thresh = self.lv_int(unit, &COLOSSAL_V.hp_per_threshold, 0).max(1);
            let max_hp = self.stats.get(unit).map_or(0, |s| s.max_hp.to_int());
            let base_stacks = (max_hp / hp_thresh).clamp(0, i32::from(u16::MAX)) as u16;
            let doubled = self.has_effect(unit, Ef::TRAMPLE)
                && self.lv_int(unit, &COLOSSAL_V.trample_bonus, 0) > 0;
            let stacks = if doubled {
                base_stacks.saturating_mul(2)
            } else {
                base_stacks
            };
            self.lay_mod(
                unit,
                Mk::stacks_mod(
                    Ef::COLOSSAL,
                    CoreDispel::No,
                    stacks,
                    u16::MAX,
                    StatDelta::ZERO,
                ),
                unit,
                Ab::COLOSSAL,
                2,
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
                    let buff = dotaoss_sim::game::StatBuff {
                        effect: Ef::TRAMPLE,
                        buff: Buff::flat(&[(Stat::SlowResistPct, extra_pct)]),
                        undispellable: true,
                    };
                    self.lay_mod(unit, buff, unit, Ab::COLOSSAL, 2);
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
    #[inline(never)]
    pub fn teardown_primal_beast(&mut self, entity: Entity, full: bool) {
        self.clear_onslaught_push(entity);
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
