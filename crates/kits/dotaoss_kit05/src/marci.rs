use dotaoss_core::heroes::marci::data::{
    MARCI_BODYGUARD_V, MARCI_COMPANION_RUN_V, MARCI_GRAPPLE_V, MARCI_SPECIAL_DELIVERY_V,
    MARCI_UNLEASH_V,
};
use dotaoss_core::{
    BarrierKind, Dispel as CoreDispel, ModifierKind as Mk, StatDelta, clamp_to_map, isqrt64,
    move_towards, point_ahead, point_along, rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, RelocationCause,
    Target, Vec2,
};
use dotaoss_sim::game::systems::marci::{MAX_MARCI_RECORDS, UnleashState};
use dotaoss_sim::game::{
    BarrierStore, CastCx, CastResult, CooldownAdjust, Dispel, DispelPower, Entity, Errand, Landed,
    Landing, Modifier, Push, PushPhase, RemovalReason, WENT_OFF, World, plain, retain_state,
};

#[dotaoss_derive::kit(MarciKit)]
impl World {
    fn dispose_landing_pos(&self, marci: Entity, from: Vec2, to: Vec2, dist: i32) -> Vec2 {
        if from == to {
            let facing = self.facing_of(marci);
            let opp = Angle {
                brads: facing.brads.wrapping_add(32_768),
            };
            clamp_to_map(point_ahead(from, opp, r::units(dist)))
        } else {
            let dir_back = from - to;
            clamp_to_map(point_along(from, from + dir_back, r::units(dist)))
        }
    }

    pub fn cast_marci_dispose(&mut self, cast: CastCx) -> CastResult {
        let (marci, lvl) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        if self.foes(marci, uc.target) && self.blocks_instant_effect(uc.target, false) {
            return WENT_OFF;
        }
        let d = &MARCI_GRAPPLE_V;
        let dist = self.lv_int(marci, &d.throw_distance_behind, lvl).max(0);
        let duration = self.lv_ticks(marci, &d.air_duration, lvl).max(1);
        let aim = self.dispose_landing_pos(marci, uc.from, uc.to, dist);
        let mut push = self.marci_arc(marci, Ab::MARCI_DISPOSE, uc.to, aim, duration, Some(lvl));
        push.effect = Some(Ef::MARCI_DISPOSE_MOTION);
        if !self.start_forced_motion(uc.target, push) {
            return None;
        }
        self.cancel_action(uc.target);
        WENT_OFF
    }

    pub fn cast_marci_rebound(&mut self, cast: CastCx) -> CastResult {
        let (marci, lvl, target) = (cast.caster, cast.level, cast.target);
        let uc = self.unit_aimed(cast)?;
        if self.foes(marci, uc.target)
            && (self.blocks_instant_effect(uc.target, false)
                || self.try_spell_block(uc.target, uc.side))
        {
            return WENT_OFF;
        }
        let max_jump = r::units(self.lv_int(marci, &MARCI_COMPANION_RUN_V.max_jump_distance, lvl));
        let aim = match target {
            Target::VectorUnit { end, .. } => move_towards(uc.to, clamp_to_map(end), max_jump),
            _ if uc.from == uc.to => point_ahead(uc.to, self.facing_of(marci), max_jump),
            _ => point_along(uc.to, uc.to + (uc.to - uc.from), max_jump),
        };
        let carry = self.ability_auto_cast(marci, Ab::MARCI_REBOUND)
            && self.team.get(marci) == self.team.get(uc.target);
        plain(self.start_forced_motion(
            marci,
            Push {
                phase: PushPhase::ReboundDash {
                    anchor: uc.target,
                    origin: uc.to,
                    offset: aim - uc.to,
                    level: lvl as u8,
                    carry,
                },
                ..self.push_from(
                    marci,
                    Inflictor::Ability(Ab::MARCI_REBOUND),
                    [uc.from, uc.to],
                    r::units(self.lv_int(marci, &MARCI_COMPANION_RUN_V.move_speed, lvl)),
                )
            },
        ))
    }

    fn marci_arc(
        &self,
        source: Entity,
        ability: Ab,
        from: Vec2,
        aim: Vec2,
        duration: u32,
        level: Option<usize>,
    ) -> Push {
        let landing = level.map(|level| Landing {
            damage: 0,
            health_growth: None,
            level: level as u8,
            kind: Dk::Magical,
            stun: 0,
            origin: self.running_cast_origin(Some(source)),
            leap: None,
            area_radius: 0,
        });
        let height = if ability == Ab::MARCI_DISPOSE {
            dotaoss_core::MARCI_DISPOSE_FORCED_HEIGHT
        } else {
            dotaoss_core::MARCI_REBOUND_FORCED_HEIGHT
        };
        self.push_from(
            source,
            Inflictor::Ability(ability),
            [from, clamp_to_map(aim)],
            Fixed::ZERO,
        )
        .in_arc(self.tick, duration, height, 0, landing)
    }

    pub fn tick_rebound_dash(&mut self, marci: Entity, at: Vec2, mut push: Push) {
        let PushPhase::ReboundDash {
            anchor,
            origin,
            offset,
            level,
            carry,
        } = push.phase
        else {
            unreachable!();
        };
        let lvl = usize::from(level);
        let abort = self.lv_int(marci, &MARCI_COMPANION_RUN_V.target_abort_distance, lvl);
        let Some(to) = self.pos(anchor).filter(|&to| {
            self.alive(anchor)
                && self
                    .stats
                    .get(anchor)
                    .is_some_and(|stat| !stat.out_of_world && !stat.invulnerable)
                && (self.team.get(marci) == self.team.get(anchor)
                    || !self.blocks_instant_effect(anchor, false))
                && to.within(origin, r::units(abort))
        }) else {
            self.finish_push_position(marci, at);
            return;
        };
        let next = move_towards(at, to, dotaoss_core::per_tick(push.speed));
        if next != to {
            push.aim = to;
            self.move_pushed_unit(marci, next);
            self.push.insert(marci, push);
            return;
        }
        self.grant_rebound_speed(marci, anchor, lvl);
        let aim = to + offset;
        let duration = self.rebound_lob_ticks(marci, offset, lvl);
        self.move_pushed_unit(marci, to);
        self.push.insert(
            marci,
            self.marci_arc(marci, Ab::MARCI_REBOUND, to, aim, duration, Some(lvl)),
        );
        if carry
            && !self.rooted_or_leashed(anchor)
            && self.start_forced_motion(
                anchor,
                self.marci_arc(marci, Ab::MARCI_REBOUND, to, aim, duration, None),
            )
        {
            self.cancel_action(anchor);
        }
    }

    fn rebound_lob_ticks(&self, marci: Entity, offset: Vec2, lvl: usize) -> u32 {
        let d = &MARCI_COMPANION_RUN_V;
        let dist = isqrt64(offset.distance_squared(Vec2::ZERO));
        let max_dist = i64::from(r::units(self.lv_int(marci, &d.max_jump_distance, lvl)).raw);
        let min = self.lv_ticks(marci, &d.min_lob_travel_time, lvl).max(1);
        let max = self.lv_ticks(marci, &d.max_lob_travel_time, lvl).max(min);
        min + (i64::from(max - min) * dist.min(max_dist) / max_dist.max(1)) as u32
    }

    /// E — Bodyguard: shares 75% of passive lifesteal & damage with an allied hero, grants a
    /// shared all-damage barrier, and enables counter-attacks against enemies attacking the ally.
    pub fn cast_marci_bodyguard(&mut self, cast: CastCx) -> CastResult {
        let (marci, lvl) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let d = &MARCI_BODYGUARD_V;
        let dur = self.lv_ticks(marci, &d.bodyguard_duration, lvl);
        if self.lv_int(marci, &d.strong_dispel, lvl) > 0 {
            self.dispel(uc.target, Dispel::Debuffs, DispelPower::Strong);
            self.dispel(marci, Dispel::Debuffs, DispelPower::Strong);
        }
        let guarded = Mk::stat_mod(
            Ef::MARCI_BODYGUARDED,
            self.laid_stat(Ef::MARCI_BODYGUARDED, marci, lvl).delta,
            Default::default(),
        );
        let pool_id = self.start_bodyguard_barrier(marci, uc.target, lvl);
        let mut ally_mod = Modifier::from_delta(
            guarded,
            Some(marci),
            Some(Inflictor::Ability(Ab::MARCI_BODYGUARD)),
            Some(dur),
        );
        // Marci wears it as well, for nothing more than her passive gives her already.
        let mut marci_mod = Modifier::from_delta(
            Mk::state(Ef::MARCI_BODYGUARDED, Default::default()),
            Some(marci),
            Some(Inflictor::Ability(Ab::MARCI_BODYGUARD)),
            Some(dur),
        );
        if let Some(pool_id) = pool_id {
            ally_mod = ally_mod.with_barrier_store(BarrierStore::Pool(pool_id));
            marci_mod = marci_mod.with_barrier_store(BarrierStore::Pool(pool_id));
        }
        self.put_modifier(uc.target, ally_mod);
        self.put_modifier(marci, marci_mod);
        if let Some(pool_id) = pool_id {
            self.modifiers.cleanup_unattached_pool(pool_id);
        }
        self.ensure_stats(uc.target);
        WENT_OFF
    }

    fn bodyguard_pairs_bearing(&self, entity: Entity) -> Vec<(Entity, [Option<Entity>; 2])> {
        let mut pairs = Vec::new();
        for (pool_id, pool) in self.modifiers.barrier_pools_bearing(entity) {
            let caster = pool.bearers.into_iter().flatten().find_map(|bearer| {
                self.modifiers.get(bearer)?.active().find_map(|held| {
                    (held.effect_id() == Ef::MARCI_BODYGUARDED
                        && self.modifiers.extra(held).barrier_store()
                            == BarrierStore::Pool(pool_id))
                    .then_some(held.source)
                    .flatten()
                })
            });
            if let Some(caster) = caster {
                pairs.push((caster, pool.bearers));
            }
        }
        pairs
    }

    fn clear_bodyguard_pair(&mut self, caster: Entity, bearers: [Option<Entity>; 2]) {
        for on in bearers.into_iter().flatten() {
            self.remove_modifiers_where(on, RemovalReason::Expired, |modifier| {
                modifier.kind.effect_id() == Ef::MARCI_BODYGUARDED
                    && modifier.source == Some(caster)
            });
            if on != caster {
                self.ensure_stats(on);
            }
        }
    }

    fn start_bodyguard_barrier(
        &mut self,
        caster: Entity,
        ally: Entity,
        lvl: usize,
    ) -> Option<dotaoss_sim::game::PoolId> {
        for (source, bearers) in self.bodyguard_pairs_bearing(caster) {
            if source == caster {
                self.clear_bodyguard_pair(caster, bearers);
            }
        }
        let d = &MARCI_BODYGUARD_V;
        let capacity = Fixed::from_int(self.lv_int(caster, &d.shared_barrier, lvl));
        self.modifiers
            .create_barrier_pool([Some(caster), Some(ally)], capacity, BarrierKind::All)
    }

    /// Innate — Special Delivery: instantly summons Marci's living courier to her position,
    /// pulling items from stash first if the courier started in the fountain.
    pub fn cast_marci_special_delivery(&mut self, cast: CastCx) -> CastResult {
        let marci = cast.caster;
        let pos = self.alive(marci).then(|| self.pos(marci)).flatten()?;
        let seat_idx = self.seats.iter().position(|s| s.unit == Some(marci))?;
        let courier = self.seats[seat_idx].courier.filter(|&c| self.alive(c))?;
        if self.at_shop(courier) {
            self.transfer_courier_stash(seat_idx, courier);
        }
        self.relocate_unit(
            courier,
            pos,
            dotaoss_sim::game::RelocateSpec {
                cause: RelocationCause::Teleport,
                order: dotaoss_core::OrderAfter::Stop,
                ..Default::default()
            },
        )
        .landing()?;
        self.errand.insert(courier, Errand::Whistled);
        let base = self.lv_ticks(marci, &MARCI_SPECIAL_DELIVERY_V.ability_cooldown, 0);
        Some(CooldownAdjust::Set(self.cooldown_after_rate(marci, base)))
    }

    /// R — Unleash: grants Fury attack speed bursts, bonus MS, and AoE slowing pulses on each
    /// combo's final strike (plus Basic Dispel, CD reduction, and Silence pulses with Scepter).
    pub fn cast_marci_unleash(&mut self, cast: CastCx) -> CastResult {
        let (marci, lvl) = (cast.caster, cast.level);
        if !self.alive(marci) {
            return None;
        }
        let d = &MARCI_UNLEASH_V;
        let dur = self.lv_ticks(marci, &d.duration, lvl);
        let charges = self.lv_int(marci, &d.charges_per_flurry, lvl).max(1) as u8;
        if self.lv_int(marci, &d.dispel, lvl) > 0 {
            self.dispel(marci, Dispel::Debuffs, DispelPower::Basic);
        }
        let unleash_mod = Mk::stat_mod(
            Ef::MARCI_UNLEASH,
            self.laid_stat(Ef::MARCI_UNLEASH, marci, lvl).delta,
            Default::default(),
        );
        self.remove_effect(marci, RemovalReason::Replaced, Ef::MARCI_UNLEASH_FLURRY_CD);
        self.lay_mod(marci, unleash_mod, marci, Ab::MARCI_UNLEASH, dur);
        self.apply_unleash_flurry(marci, lvl, dur, charges);
        self.marci.unleashes.retain(|u| u.unit != marci);
        if self.marci.unleashes.len() >= MAX_MARCI_RECORDS {
            let old = self.marci.unleashes.remove(0);
            self.clear_unleash_flurry(old.unit);
        }
        self.marci.unleashes.push(UnleashState {
            unit: marci,
            level: lvl as u8,
            charges_left: charges,
            last_hit_tick: 0,
            cd_until: 0,
            struck: 0,
        });
        self.ensure_stats(marci);
        WENT_OFF
    }

    fn apply_unleash_flurry(&mut self, unit: Entity, level: usize, duration: u32, charges: u8) {
        let count = u16::from(charges.max(1));
        let bonus_as = i32::from(
            self.laid_stat(Ef::MARCI_UNLEASH_FLURRY, unit, level)
                .delta
                .attack_speed,
        );
        let flurry = Modifier::from_delta(
            Mk::stacks_mod(
                Ef::MARCI_UNLEASH_FLURRY,
                CoreDispel::No,
                count,
                count,
                StatDelta::ZERO,
            ),
            Some(unit),
            Some(Inflictor::Ability(Ab::MARCI_UNLEASH)),
            Some(duration),
        )
        .with_cached_radius(Some(bonus_as));
        self.put_modifier(unit, flurry);
        self.ensure_stats(unit);
    }

    fn emit_unleash_pulse(&mut self, marci: Entity, lvl: usize, center: Vec2) {
        let d = &MARCI_UNLEASH_V;
        let radius = self.lv_int(marci, &d.pulse_radius, lvl);
        let dmg = self.lv_int(marci, &d.pulse_damage, lvl);
        let silence_dur = self.lv_ticks(marci, &d.pulse_silence_duration, lvl);
        let silence_mod = (silence_dur > 0).then_some(Mk::Marker {
            effect: Ef::MARCI_UNLEASH_PULSE_SILENCE,
        });
        for v in
            self.enemy_area_targets(marci, center, dotaoss_sim::game::Radius::aoe(radius), true)
        {
            self.note_unleash_strike(marci, v);
            if let Some(sil) = silence_mod {
                self.lay_mod(v, sil, marci, Ab::MARCI_UNLEASH, silence_dur);
            }
            self.magic_hit(marci, Ab::MARCI_UNLEASH, v, dmg);
            self.ensure_stats(v);
        }
    }

    /// Remembers that the Unleash of `marci` struck the hero `victim`.
    fn note_unleash_strike(&mut self, marci: Entity, victim: Entity) {
        let seat = self.hero_seat_bit(victim);
        if let Some(state) = self.marci.unleashes.iter_mut().find(|u| u.unit == marci) {
            state.struck |= seat;
        }
    }

    fn hero_seat_bit(&self, hero: Entity) -> u32 {
        self.owner_seat_of(hero)
            .filter(|_| self.is_non_illusion_hero(hero))
            .and_then(|slot| 1_u32.checked_shl(slot.index() as u32))
            .unwrap_or(0)
    }

    fn start_unleash_flurry_cd(&mut self, unit: Entity, lvl: usize) -> u32 {
        let cd_ticks = self
            .lv_ticks(unit, &MARCI_UNLEASH_V.time_between_flurries, lvl)
            .max(1);
        let cd_until = self.tick.saturating_add(cd_ticks);
        let gain_before = self.current_attack_gain(unit);
        self.remove_effect(unit, RemovalReason::Replaced, Ef::MARCI_UNLEASH_FLURRY);
        let cd_mod = Mk::Marker {
            effect: Ef::MARCI_UNLEASH_FLURRY_CD,
        };
        self.lay_stat_mod(unit, cd_mod, unit, Ab::MARCI_UNLEASH, cd_ticks);
        self.rescale_attack_cooldown(unit, gain_before);
        cd_until
    }

    #[inline(never)]
    pub fn tick_marci(&mut self) {
        self.tick_marci_unleashes();
    }

    pub fn land_marci_motion(&mut self, on: Entity, push: Push, landing: Vec2, data: Landing) {
        let Inflictor::Ability(ability) = push.inflictor else {
            return;
        };
        let level = usize::from(data.level);
        let (radius, damage, duration) = if ability == Ab::MARCI_DISPOSE {
            let d = &MARCI_GRAPPLE_V;
            (&d.landing_radius, &d.impact_damage, &d.debuff_duration)
        } else {
            let d = &MARCI_COMPANION_RUN_V;
            (&d.landing_radius, &d.impact_damage, &d.debuff_duration)
        };
        let radius = self.lv_int(push.source, radius, level);
        let damage = self.lv_int(push.source, damage, level);
        let duration = self.lv_ticks(push.source, duration, level);
        let effect = if ability == Ab::MARCI_DISPOSE {
            self.fell_trees_along(
                landing,
                landing,
                self.ability_reach_units(push.source, Ab::MARCI_DISPOSE, radius),
                push.source,
            );
            Mk::stat_mod(
                Ef::MARCI_DISPOSE_SLOW,
                self.laid_stat(Ef::MARCI_DISPOSE_SLOW, push.source, level)
                    .delta,
                Default::default(),
            )
        } else {
            Mk::Stunned.into()
        };
        let mut targets = self.enemy_area_targets(
            push.source,
            landing,
            dotaoss_sim::game::Radius::aoe(radius),
            true,
        );
        if ability == Ab::MARCI_DISPOSE
            && self.valid_area_enemy(push.team, on, false)
            && !targets.contains(&on)
        {
            targets.push(on);
        }
        for target in targets {
            self.lay_mod(target, effect, push.source, ability, duration);
            self.push_late_spell_hit(
                data.origin,
                Some(push.source),
                ability,
                target,
                damage,
                Dk::Magical,
            );
            self.ensure_stats(target);
        }
    }

    fn grant_rebound_speed(&mut self, caster: Entity, anchor: Entity, lvl: usize) {
        let d = &MARCI_COMPANION_RUN_V;
        let buff_dur = self.lv_ticks(caster, &d.ally_buff_duration, lvl);
        let ms_mod = Mk::stat_mod(
            Ef::MARCI_REBOUND_SPEED,
            self.laid_stat(Ef::MARCI_REBOUND_SPEED, caster, lvl).delta,
            Default::default(),
        );
        if self.team.get(caster) == self.team.get(anchor) {
            self.lay_stat_mod(anchor, ms_mod, caster, Ab::MARCI_REBOUND, buff_dur);
        }
        if self.has_shard(caster) {
            self.lay_stat_mod(caster, ms_mod, caster, Ab::MARCI_REBOUND, buff_dur);
        }
    }

    fn tick_marci_unleashes(&mut self) {
        retain_state!(self.marci.unleashes, |state| self.advance_unleash(state));
    }

    fn advance_unleash(&mut self, state: &mut UnleashState) -> bool {
        let remaining = self
            .modifiers
            .get(state.unit)
            .and_then(|modifiers| {
                modifiers
                    .active()
                    .find(|held| held.kind.effect_id() == Ef::MARCI_UNLEASH)
                    .and_then(|held| held.ticks_left.get())
            })
            .unwrap_or(0);
        if !self.alive(state.unit) || remaining == 0 {
            self.clear_unleash_flurry(state.unit);
            return false;
        }
        let level = usize::from(state.level);
        let max_charges = self.lv_int(state.unit, &MARCI_UNLEASH_V.charges_per_flurry, level) as u8;
        if state.cd_until != 0 {
            if self.tick >= state.cd_until {
                state.cd_until = 0;
                state.charges_left = max_charges;
                state.last_hit_tick = 0;
                self.apply_unleash_flurry(state.unit, level, remaining, max_charges);
            }
        } else if state.charges_left < max_charges {
            let window = self.lv_ticks(state.unit, &MARCI_UNLEASH_V.max_time_window_per_hit, level);
            if self.tick >= state.last_hit_tick.saturating_add(window) {
                state.charges_left = 0;
                state.cd_until = self.start_unleash_flurry_cd(state.unit, level);
            }
        }
        true
    }

    fn clear_unleash_flurry(&mut self, unit: Entity) {
        self.remove_stat_modifiers_where(unit, RemovalReason::Expired, |held| {
            matches!(
                held.kind.effect_id(),
                Ef::MARCI_UNLEASH | Ef::MARCI_UNLEASH_FLURRY | Ef::MARCI_UNLEASH_FLURRY_CD
            )
        });
    }

    pub fn on_attack_landed_marci(&mut self, by: Entity, on: Entity, blow: &Landed) {
        self.on_unleash_attack(by, on, blow.at);
    }

    fn on_unleash_attack(&mut self, by: Entity, on: Entity, at: Vec2) {
        let Some(pos) = self.marci.unleashes.iter().position(|u| u.unit == by) else {
            return;
        };
        let st = self.marci.unleashes[pos];
        if st.cd_until != 0 || st.charges_left == 0 {
            return;
        }
        let lvl = usize::from(st.level);
        let d = &MARCI_UNLEASH_V;
        let debuff_dur = self.lv_ticks(by, &d.pulse_debuff_duration, lvl);
        if self.alive(on) && self.foes(by, on) {
            let slow_mod = Mk::stat_mod(
                Ef::MARCI_UNLEASH_PULSE_DEBUFF,
                self.laid_stat(Ef::MARCI_UNLEASH_PULSE_DEBUFF, by, lvl)
                    .delta,
                Default::default(),
            );
            self.lay_stat_mod(on, slow_mod, by, Ab::MARCI_UNLEASH, debuff_dur);
        }
        self.note_unleash_strike(by, on);
        let next_charges = st.charges_left - 1;
        self.marci.unleashes[pos].charges_left = next_charges;
        self.marci.unleashes[pos].last_hit_tick = self.tick;
        if next_charges == 0 {
            self.emit_unleash_pulse(by, lvl, at);
            let cd_until = self.start_unleash_flurry_cd(by, lvl);
            if let Some(slot) = self.marci.unleashes.iter_mut().find(|u| u.unit == by) {
                slot.cd_until = cd_until;
            }
        } else if let Some(mods) = self.modifiers.get_mut(by) {
            for held in mods.iter_mut() {
                if let Mk::Stacks {
                    effect: Ef::MARCI_UNLEASH_FLURRY,
                    stacks,
                    ..
                } = &mut held.kind
                {
                    *stacks = u16::from(next_charges);
                }
            }
        }
    }

    /// Scepter Unleash: casting any other ability while Unleash is active emits an Unleash pulse.
    pub fn on_ability_cast_marci(&mut self, caster: Entity, ability: Ab) {
        if ability == Ab::MARCI_UNLEASH || !self.has_scepter(caster) {
            return;
        }
        if let Some(lvl) = self
            .marci
            .unleashes
            .iter()
            .find(|u| u.unit == caster)
            .map(|u| usize::from(u.level))
            && let Some(at) = self.pos(caster)
        {
            self.emit_unleash_pulse(caster, lvl, at);
        }
    }

    /// L25R Talent: extends active Unleash duration by `extend_duration` (6s) on the kill of a hero
    /// it has struck.
    #[inline(never)]
    pub fn on_kill_marci(&mut self, killer: Entity, victim: Entity) {
        let seat = self.hero_seat_bit(victim);
        let Some(lvl) = self
            .marci
            .unleashes
            .iter()
            .find(|u| u.unit == killer && u.struck & seat != 0)
            .map(|u| usize::from(u.level))
        else {
            return;
        };
        let extend = self.lv_ticks(killer, &MARCI_UNLEASH_V.extend_duration, lvl);
        if extend == 0 {
            return;
        }
        if let Some(mods) = self.modifiers.get_mut(killer) {
            for h in mods.iter_mut() {
                if matches!(
                    h.kind.effect_id(),
                    Ef::MARCI_UNLEASH | Ef::MARCI_UNLEASH_FLURRY
                ) {
                    h.prolong(extend);
                }
            }
        }
    }

    pub fn interrupt_marci_motion(&mut self, on: Entity) {
        if self.push.get(on).is_some_and(|push| push.is_marci_motion())
            && let Some(at) = self.pos(on)
        {
            self.finish_push_position(on, at);
        }
    }

    /// Cleans up Marci runtime state across Death, Reincarnation, Reset, and Despawn.
    #[inline(never)]
    pub fn teardown_marci(&mut self, entity: Entity, full: bool) {
        self.interrupt_marci_motion(entity);
        if !self.push.is_empty() {
            let carried: Vec<_> = self
                .entities
                .iter()
                .filter(|&unit| {
                    self.push.get(unit).is_some_and(|push| {
                        push.source == entity
                            && push.is_marci_motion()
                            && (full || push.inflictor == Inflictor::Ability(Ab::MARCI_REBOUND))
                    })
                })
                .collect();
            for unit in carried {
                self.interrupt_marci_motion(unit);
            }
        }
        for (caster, bearers) in self.bodyguard_pairs_bearing(entity) {
            self.clear_bodyguard_pair(caster, bearers);
        }
        self.marci.unleashes.retain(|u| u.unit != entity);
    }
}
