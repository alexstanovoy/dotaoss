use dotaoss_core::heroes::void_spirit::data::{
    VOID_SPIRIT_AETHER_REMNANT_V, VOID_SPIRIT_ASTRAL_STEP_V, VOID_SPIRIT_DISSIMILATE_V,
    VOID_SPIRIT_RESONANT_PULSE_V,
};
use dotaoss_core::{
    BarrierKind, Dispel as CoreDispel, ModifierKind, clamp_to_map, isqrt64, move_towards, per_tick,
    point_along, rules,
};
use dotaoss_proto::RelocationCause;
use dotaoss_proto::{
    AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2,
};
use dotaoss_sim::game::systems::void_spirit::{
    AetherPull, AetherRemnant, AstralMarkTarget, DissimilateState, MAX_AETHER_REMNANTS,
    MAX_AETHER_REMNANTS_PER_HERO, MAX_RESONANT_PULSES, ResonantPulseWave, dissimilate_portals,
};
use dotaoss_sim::game::{
    CastCx, CastResult, CooldownAdjust, Entity, Hit, InstantAttackSpec, Modifier, RemovalReason,
    WENT_OFF, World, push_bounded, retain_state,
};

#[dotaoss_derive::kit(VoidSpiritKit)]
impl World {
    /// Steers Void Spirit's active Dissimilate exit portal to the portal nearest `pos`.
    pub fn steer_dissimilate(&mut self, unit: Entity, pos: Vec2) -> bool {
        let Some(state) = self
            .void_spirit
            .dissimilates
            .iter_mut()
            .find(|d| d.caster == unit)
        else {
            return false;
        };
        if let Some((best, _)) = state
            .portals
            .iter()
            .enumerate()
            .min_by_key(|(_, p)| p.distance_squared(pos))
        {
            state.chosen_idx = best as u8;
        }
        true
    }

    /// Q — Aether Remnant: dispatches a watching remnant that pulls and damages the first enemy
    /// crossing its gaze path (Shard pierces creeps with periodic damage and pulls heroes only).
    pub fn cast_aether_remnant(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let Target::Vector { start, end } = target else {
            return None;
        };
        let (origin, aim, _) =
            self.validate_point_cast(caster, AbilityId::AETHER_REMNANT, Target::Pos(start), None)?;
        let gaze = dotaoss_core::facing_towards(start, end);
        let idx = level.min(3);
        let data = &VOID_SPIRIT_AETHER_REMNANT_V;
        let speed = self.lv_int(caster, &data.projectile_speed, idx).max(100);
        let act_ticks = self
            .lv_ticks(caster, &data.activation_delay, idx)
            .clamp(0, u32::from(u16::MAX)) as u16;
        let dur = self
            .lv_ticks(caster, &data.duration, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let shard = self.lv_int(caster, &data.pierces_creeps, idx) > 0;

        let owner_count = self
            .void_spirit
            .remnants
            .iter()
            .filter(|r| r.owner == caster)
            .count();
        if owner_count >= MAX_AETHER_REMNANTS_PER_HERO
            && let Some(oldest) = self
                .void_spirit
                .remnants
                .iter()
                .position(|r| r.owner == caster)
        {
            self.void_spirit.remnants.remove(oldest);
        }
        push_bounded(
            &mut self.void_spirit.remnants,
            MAX_AETHER_REMNANTS,
            AetherRemnant {
                owner: caster,
                level: idx as u8,
                pos: origin,
                target_pos: aim,
                gaze,
                speed_per_tick: per_tick(Fixed::from_int(speed)),
                arrived: origin == aim,
                activate_ticks: act_ticks,
                ticks_left: dur,
                think_acc: 0,
                creep_tick_acc: 0,
                shard,
                watch_ticks: 0,
            },
        );
        WENT_OFF
    }

    /// W — Dissimilate: banishes Void Spirit into 7 (or 13 with L20R) ground portals, letting the
    /// player steer exit via Move orders, then emerges dealing AoE Magical damage (and L25L root).
    pub fn cast_dissimilate(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) || self.rooted(caster) || self.leashed(caster) {
            return None;
        }
        let origin = self.pos(caster)?;
        let idx = level.min(3);
        let data = &VOID_SPIRIT_DISSIMILATE_V;
        let phase_ticks = self
            .lv_ticks(caster, &data.phase_duration, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let ring_offset = self.lv_aoe(caster, &data.first_ring_distance_offset, idx);
        let has_outer = self.lv_int(caster, &data.has_outer_ring, idx) > 0;

        let facing = self
            .transform
            .get(caster)
            .map_or(Angle { brads: 0 }, |tr| tr.facing);
        let portals = dissimilate_portals(origin, facing, ring_offset, has_outer);

        self.disjoint(caster);
        self.put_stat_modifier(
            caster,
            Modifier::new(
                ModifierKind::Marker {
                    effect: EffectId::DISSIMILATE_PHASE,
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::DISSIMILATE)),
                Some(u32::from(phase_ticks)),
            ),
        );

        self.void_spirit.dissimilates.retain(|d| d.caster != caster);
        self.void_spirit.dissimilates.push(DissimilateState {
            caster,
            level: idx as u8,
            portals,
            chosen_idx: 0,
            ticks_left: phase_ticks,
        });
        WENT_OFF
    }

    /// E — Resonant Pulse: emits an expanding Magical pulse and grants a Physical damage barrier
    /// scaled by each enemy hero hit (Scepter adds 2 charges and silences hit enemies).
    pub fn cast_resonant_pulse(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let origin = self.pos(caster)?;
        let idx = level.min(3);
        let data = &VOID_SPIRIT_RESONANT_PULSE_V;
        let max_charges = self.lv_int(caster, &data.max_charges, idx);
        let adjust = if max_charges > 0 {
            self.consume_ability_charge(caster, AbilityId::RESONANT_PULSE)?
        } else {
            CooldownAdjust::None
        };

        let base_absorb = self.lv_int(caster, &data.base_absorb_amount, idx).max(1);
        let buff_dur = self.lv_ticks(caster, &data.buff_duration, idx);
        let radius = self.lv_int(caster, &data.radius, idx);
        let speed = self.lv_int(caster, &data.speed, idx).max(300);

        self.refresh_resonant_pulse_barrier(caster, base_absorb, buff_dur);

        for wave in self
            .void_spirit
            .pulses
            .iter_mut()
            .filter(|wave| wave.caster == caster)
        {
            wave.barrier_open = false;
            wave.returns.clear();
        }
        let mut wave = ResonantPulseWave {
            caster,
            origin,
            level: idx as u8,
            cur_radius: 0,
            max_radius: radius,
            speed_per_tick: (speed / rules::TICKS_PER_SECOND as i32).max(1),
            hit: Vec::new(),
            barrier_open: true,
            returns: Vec::new(),
        };
        self.advance_pulse_wave(&mut wave, origin);
        push_bounded(&mut self.void_spirit.pulses, MAX_RESONANT_PULSES, wave);
        Some(adjust)
    }

    fn refresh_resonant_pulse_barrier(&mut self, caster: Entity, base_absorb: i32, buff_dur: u32) {
        let existing_barrier = self.modifiers.get(caster).map_or(0, |mods| {
            mods.active()
                .filter_map(|held| match held.kind {
                    ModifierKind::Barrier {
                        effect: EffectId::RESONANT_PULSE_BARRIER,
                        remaining,
                        ..
                    } => Some(remaining.max(0)),
                    _ => None,
                })
                .sum()
        });
        self.remove_effect(
            caster,
            RemovalReason::Replaced,
            EffectId::RESONANT_PULSE_BARRIER,
        );
        self.put_stat_modifier(
            caster,
            Modifier::new(
                ModifierKind::Barrier {
                    effect: EffectId::RESONANT_PULSE_BARRIER,
                    dispel: CoreDispel::Basic,
                    kind: BarrierKind::PhysicalAttack,
                    remaining: existing_barrier.saturating_add(base_absorb),
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::RESONANT_PULSE)),
                Some(buff_dur),
            ),
        );
    }

    fn astral_step_landing(&self, caster: Entity, start: Vec2, aim: Vec2, idx: usize) -> Vec2 {
        let data = &VOID_SPIRIT_ASTRAL_STEP_V;
        let min_dist = self.lv_int(caster, &data.min_travel_distance, idx);
        let max_dist = self.reach_of(caster, self.lv_int(caster, &data.max_travel_distance, idx));
        let raw_dist = (isqrt64(start.distance_squared(aim)) >> Fixed::FRAC_BITS) as i32;
        let travel = raw_dist.clamp(min_dist, max_dist.max(min_dist));
        let dest = if aim == start {
            clamp_to_map(Vec2 {
                x: start.x + Fixed::from_int(travel),
                y: start.y,
            })
        } else {
            clamp_to_map(point_along(start, aim, rules::units(travel)))
        };
        self.resolve_landing_for(caster, dest).at
    }

    fn apply_astral_step_hit(&mut self, caster: Entity, victim: Entity, idx: usize) {
        let data = &VOID_SPIRIT_ASTRAL_STEP_V;
        let pop_delay = self
            .lv_ticks(caster, &data.pop_damage_delay, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let pop_dmg = self.lv_int(caster, &data.pop_damage, idx);
        let slow_pct = self.lv_int(caster, &data.movement_slow_pct, idx) as i16;
        let crit_pct = self
            .lv_int(caster, &data.crit_damage, idx)
            .clamp(0, i32::from(u16::MAX)) as u16;
        let potency = self.backstab_potency(caster, victim, self.item_potency(caster));
        let bonus = self.lv_int(caster, &data.bonus_potency, idx) as u16 * 100;
        let potency =
            dotaoss_core::ItemPotency::from_bp(potency.basis_points().saturating_add(bonus));
        self.perform_instant_attack(InstantAttackSpec {
            roll_damage: true,
            true_strike: true,
            no_cleave: true,
            item_potency: Some(potency),
            min_crit_pct: crit_pct,
            ..InstantAttackSpec::with_procs(
                caster,
                victim,
                dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::ASTRAL_STEP),
            )
        });
        self.put_stat_modifier(
            victim,
            Modifier::new(
                ModifierKind::AstralStepMark {
                    slow_pct,
                    damage: pop_dmg,
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::ASTRAL_STEP)),
                Some(u32::from(pop_delay)),
            ),
        );
        let target = AstralMarkTarget { victim, caster };
        if self.has_astral_mark(victim, caster) && !self.void_spirit.astral_marks.contains(&target)
        {
            self.void_spirit.astral_marks.push(target);
        }
    }

    /// R — Astral Step: charge-based instant dash striking all enemies along the path with an
    /// instant attack, Void Mark slow, and delayed Magical detonation.
    pub fn cast_astral_step(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        if !self.alive(caster) || self.rooted(caster) || self.leashed(caster) {
            return None;
        }
        let aim = match target {
            Target::Pos(p) => clamp_to_map(p),
            // A unit aim is only as good as the caster's sight of it.
            Target::Unit(id) => self
                .of_wire(id)
                .filter(|&u| self.alive(u) && self.can_see_of(caster, u))
                .and_then(|u| self.pos(u))?,
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => return None,
        };
        let start = self.pos(caster)?;
        let adjust = self.consume_ability_charge(caster, AbilityId::ASTRAL_STEP)?;
        let idx = level.min(2);
        let land = self.astral_step_landing(caster, start, aim, idx);
        self.place_unit(caster, land, RelocationCause::Blink);

        let radius = self.lv_int(caster, &VOID_SPIRIT_ASTRAL_STEP_V.radius, idx);
        let victims = self.enemies_in_line(caster, start, land, radius, true);
        for victim in victims {
            self.apply_astral_step_hit(caster, victim, idx);
        }
        Some(adjust)
    }

    pub fn on_spirit_modifier_removed(
        &mut self,
        unit: Entity,
        removed: &Modifier,
        reason: RemovalReason,
    ) {
        if let Some(caster) = removed.source {
            if removed.kind.effect_id() == EffectId::AETHER_REMNANT_PULL {
                self.end_aether_pull(unit, caster);
            }
            if removed.kind.effect_id() == EffectId::ASTRAL_STEP_DEBUFF {
                self.untrack_astral_mark(unit, caster);
            }
        }
        if matches!(reason, RemovalReason::Expired | RemovalReason::Dispelled)
            && let ModifierKind::AstralStepMark { damage, .. } = removed.kind
            && self.alive(unit)
        {
            self.push_spell_hit(
                removed.source,
                AbilityId::ASTRAL_STEP,
                unit,
                damage,
                DamageKind::Magical,
            );
        }
    }

    fn has_astral_mark(&self, victim: Entity, caster: Entity) -> bool {
        self.modifiers.get(victim).is_some_and(|mods| {
            mods.active().any(|held| {
                held.kind.effect_id() == EffectId::ASTRAL_STEP_DEBUFF && held.source == Some(caster)
            })
        })
    }

    pub fn untrack_astral_mark(&mut self, victim: Entity, caster: Entity) {
        if !self.has_astral_mark(victim, caster) {
            self.void_spirit
                .astral_marks
                .retain(|mark| *mark != AstralMarkTarget { victim, caster });
        }
    }

    /// Cleans up Void Spirit runtime state on death, reincarnation, reset, or despawn.
    #[inline(never)]
    pub fn teardown_void_spirit(&mut self, entity: Entity, full: bool) {
        self.void_spirit.dissimilates.retain(|d| d.caster != entity);
        self.void_spirit.pulls.retain(|p| p.victim != entity);
        self.void_spirit
            .astral_marks
            .retain(|mark| mark.victim != entity);
        self.remove_effect(entity, RemovalReason::Teardown, EffectId::DISSIMILATE_PHASE);
        if full {
            self.void_spirit.remnants.retain(|r| r.owner != entity);
            self.void_spirit.pulses.retain(|p| p.caster != entity);
            self.teardown_void_targets(entity);
        }
    }

    fn teardown_void_targets(&mut self, entity: Entity) {
        let pulls: Vec<_> = self
            .void_spirit
            .pulls
            .iter()
            .copied()
            .filter(|pull| pull.caster == entity)
            .collect();
        for pull in pulls {
            self.end_aether_pull(pull.victim, pull.caster);
            self.remove_stat_modifiers_where(pull.victim, RemovalReason::Teardown, |held| {
                held.kind.effect_id() == EffectId::AETHER_REMNANT_PULL
                    && held.source == Some(entity)
            });
        }
        let victims: Vec<_> = self
            .void_spirit
            .astral_marks
            .iter()
            .filter(|mark| mark.caster == entity)
            .map(|mark| mark.victim)
            .collect();
        self.void_spirit
            .astral_marks
            .retain(|mark| mark.caster != entity);
        for victim in victims {
            self.remove_stat_modifiers_where(victim, RemovalReason::Teardown, |held| {
                held.kind.effect_id() == EffectId::ASTRAL_STEP_DEBUFF && held.source == Some(entity)
            });
        }
    }

    #[inline(never)]
    pub fn tick_void_spirit(&mut self) {
        self.tick_aether_remnants();
        self.tick_aether_pulls();
        self.tick_dissimilates();
        self.tick_resonant_pulses();
        retain_state!(self.void_spirit.astral_marks, |mark| self
            .has_astral_mark(mark.victim, mark.caster));
    }

    fn aether_remnant_in_gaze(&self, r: AetherRemnant, lvl: usize) -> Vec<Entity> {
        let data = &VOID_SPIRIT_AETHER_REMNANT_V;
        let watch_dist = self.lv_aoe(r.owner, &data.remnant_watch_distance, lvl);
        let watch_rad = self.lv_int(r.owner, &data.remnant_watch_radius, lvl);
        let mut in_gaze: Vec<_> = self
            .aether_watch_ends(r, watch_dist)
            .flat_map(|end| self.enemies_in_line(r.owner, r.pos, end, watch_rad, false))
            .collect();
        in_gaze.sort_by_key(|&e| {
            (
                self.pos(e).map_or(i64::MAX, |p| p.distance_squared(r.pos)),
                e.index().0,
            )
        });
        in_gaze.dedup();
        in_gaze
    }

    fn trigger_aether_remnant(
        &mut self,
        r: AetherRemnant,
        victim: Entity,
        lvl: usize,
        impact_dmg: i32,
    ) {
        let data = &VOID_SPIRIT_AETHER_REMNANT_V;
        self.hits.push_back(Hit::spell_damage(
            Some(r.owner),
            dotaoss_core::Credit::Ability(AbilityId::AETHER_REMNANT),
            victim,
            impact_dmg,
            DamageKind::Magical,
        ));
        let Some(start) = self
            .pos(victim)
            .filter(|_| !self.blocks_instant_effect(victim, false))
        else {
            return;
        };
        let pull_ticks = self.lv_ticks(r.owner, &data.pull_duration, lvl);
        let pull_pct = self
            .lv_int(r.owner, &data.pull_destination, lvl)
            .clamp(0, 100);
        if let Some(old) = self
            .void_spirit
            .pulls
            .iter()
            .find(|p| p.victim == victim)
            .copied()
        {
            self.end_aether_pull(victim, old.caster);
        }
        let start = self.pos(victim).unwrap_or(start);
        self.lay_mod(
            victim,
            ModifierKind::Marker {
                effect: EffectId::AETHER_REMNANT_PULL,
            },
            r.owner,
            AbilityId::AETHER_REMNANT,
            pull_ticks,
        );
        if self.aether_pull_time(victim, r.owner).is_some() {
            self.cancel_action(victim);
            self.forget_walk(victim);
            let delta = r.pos - start;
            let dest = start + delta * Fixed::from_ratio(pull_pct, 100);
            self.void_spirit.pulls.push(AetherPull {
                victim,
                caster: r.owner,
                dest,
                safe: start,
            });
        }
        self.ensure_stats(victim);
    }

    fn aether_pull_time(&self, victim: Entity, caster: Entity) -> Option<u32> {
        self.modifiers
            .get(victim)?
            .active()
            .find(|held| {
                held.kind.effect_id() == EffectId::AETHER_REMNANT_PULL
                    && held.source == Some(caster)
            })?
            .ticks_left
            .get()
    }

    pub fn end_aether_pull(&mut self, victim: Entity, caster: Entity) {
        let Some(index) = self
            .void_spirit
            .pulls
            .iter()
            .position(|pull| pull.victim == victim && pull.caster == caster)
        else {
            return;
        };
        let pull = self.void_spirit.pulls.remove(index);
        if let Some(pos) = self.pos(victim) {
            let land = self.resolve_landing_for(victim, pos);
            if let Some(transform) = self.transform.get_mut(victim) {
                transform.step_to(if land.cleared { land.at } else { pull.safe });
            }
        }
    }

    fn aether_remnant_burn_creeps(&mut self, idx: usize, in_gaze: &[Entity], impact_dmg: i32) {
        let r = self.void_spirit.remnants[idx];
        let lvl = usize::from(r.level).min(3);
        let data = &VOID_SPIRIT_AETHER_REMNANT_V;
        let creep_rate = self.lv_ticks(r.owner, &data.damage_tick_rate, lvl).max(1) as u16;
        if r.creep_tick_acc < creep_rate {
            return;
        }
        self.void_spirit.remnants[idx].creep_tick_acc = 0;
        let pct = self.lv_int(r.owner, &data.creep_damage_pct, lvl);
        let creep_dmg = (i64::from(impact_dmg) * i64::from(pct) * i64::from(creep_rate)
            / (100 * i64::from(rules::TICKS_PER_SECOND)))
        .max(1) as i32;
        for &e in in_gaze {
            if self.kind.get(e) != Some(&UnitKind::Hero) {
                self.hits.push_back(Hit::spell_damage(
                    Some(r.owner),
                    dotaoss_core::Credit::Ability(AbilityId::AETHER_REMNANT),
                    e,
                    creep_dmg,
                    DamageKind::Magical,
                ));
            }
        }
    }

    fn tick_aether_remnants(&mut self) {
        if self.void_spirit.remnants.is_empty() {
            return;
        }
        let data = &VOID_SPIRIT_AETHER_REMNANT_V;
        let think_interval = data.think_interval.first().secs().ticks().max(1) as u16;
        let mut idx = 0;
        while idx < self.void_spirit.remnants.len() {
            let r = self.void_spirit.remnants[idx];
            if !self.entities.contains(r.owner) || r.ticks_left == 0 {
                self.void_spirit.remnants.remove(idx);
                continue;
            }
            let entry = &mut self.void_spirit.remnants[idx];
            entry.ticks_left -= 1;
            entry.watch_ticks += 1;
            if !entry.arrived {
                entry.pos = move_towards(entry.pos, entry.target_pos, entry.speed_per_tick);
                entry.arrived = entry.pos == entry.target_pos;
                idx += 1;
                continue;
            }
            if entry.activate_ticks > 0 {
                entry.activate_ticks -= 1;
                idx += 1;
                continue;
            }
            entry.think_acc += 1;
            entry.creep_tick_acc = entry.creep_tick_acc.saturating_add(1);
            if entry.think_acc < think_interval {
                idx += 1;
                continue;
            }
            entry.think_acc = 0;
            let r = *entry;
            let lvl = usize::from(r.level).min(3);
            let in_gaze = self.aether_remnant_in_gaze(r, lvl);
            let impact_dmg = self.lv_int(r.owner, &data.impact_damage, lvl);

            if r.shard {
                self.aether_remnant_burn_creeps(idx, &in_gaze, impact_dmg);
            }
            let trigger_target = in_gaze
                .into_iter()
                .find(|&e| !r.shard || self.kind.get(e) == Some(&UnitKind::Hero));
            if let Some(victim) = trigger_target {
                self.trigger_aether_remnant(r, victim, lvl, impact_dmg);
                self.void_spirit.remnants.remove(idx);
                continue;
            }
            idx += 1;
        }
    }

    fn tick_aether_pulls(&mut self) {
        for index in (0..self.void_spirit.pulls.len()).rev() {
            let pull = self.void_spirit.pulls[index];
            let remaining = self.aether_pull_time(pull.victim, pull.caster);
            let Some((cur, remaining)) = self
                .pos(pull.victim)
                .zip(remaining)
                .filter(|_| self.alive(pull.victim) && !self.is_debuff_immune(pull.victim))
            else {
                self.end_aether_pull(pull.victim, pull.caster);
                self.remove_modifiers_where(pull.victim, RemovalReason::Consumed, |held| {
                    held.kind.effect_id() == EffectId::AETHER_REMNANT_PULL
                        && held.source == Some(pull.caster)
                });
                continue;
            };
            let next = cur + (pull.dest - cur) * Fixed::from_ratio(1, remaining as i32);
            let next = if remaining == 1 {
                let land = self.resolve_landing_for(pull.victim, next);
                if land.cleared { land.at } else { pull.safe }
            } else {
                next
            };
            if self.landing_clear(pull.victim, next) {
                self.void_spirit.pulls[index].safe = next;
            }
            if let Some(transform) = self.transform.get_mut(pull.victim) {
                transform.step_to(next);
            }
        }
    }

    fn tick_dissimilates(&mut self) {
        let mut finished: Vec<DissimilateState> = Vec::new();
        let mut idx = 0;
        while idx < self.void_spirit.dissimilates.len() {
            let caster = self.void_spirit.dissimilates[idx].caster;
            if !self.alive(caster) {
                self.void_spirit.dissimilates.remove(idx);
                continue;
            }
            if self.void_spirit.dissimilates[idx].ticks_left <= 1 {
                finished.push(self.void_spirit.dissimilates.remove(idx));
            } else {
                self.void_spirit.dissimilates[idx].ticks_left -= 1;
                idx += 1;
            }
        }
        let data = &VOID_SPIRIT_DISSIMILATE_V;
        for d in finished {
            self.remove_effect(
                d.caster,
                RemovalReason::Expired,
                EffectId::DISSIMILATE_PHASE,
            );
            let chosen = d
                .portals
                .get(usize::from(d.chosen_idx))
                .copied()
                .unwrap_or_else(|| self.pos(d.caster).unwrap_or(Vec2::ZERO));
            let land = self.resolve_landing_for(d.caster, chosen).at;
            self.place_unit(d.caster, land, RelocationCause::Blink);
            self.ensure_stats(d.caster);

            let lvl = usize::from(d.level).min(3);
            let dmg_radius = self.lv_int(d.caster, &data.damage_radius, lvl);
            let dmg = self.lv_int(d.caster, &data.ability_damage, lvl);
            let root_ticks = self.lv_ticks(d.caster, &data.root_duration, lvl);
            let enemies = self.enemy_area_targets(
                d.caster,
                land,
                dotaoss_sim::game::Radius::aoe(dmg_radius),
                true,
            );
            for victim in enemies {
                self.hits.push_back(Hit::spell_damage(
                    Some(d.caster),
                    dotaoss_core::Credit::Ability(AbilityId::DISSIMILATE),
                    victim,
                    dmg,
                    DamageKind::Magical,
                ));
                if root_ticks > 0 {
                    self.put_stat_modifier(
                        victim,
                        Modifier::new(
                            ModifierKind::Rooted,
                            Some(d.caster),
                            Some(Inflictor::Ability(AbilityId::DISSIMILATE)),
                            Some(root_ticks),
                        ),
                    );
                }
            }
        }
    }

    fn apply_resonant_pulse_hit(
        &mut self,
        caster: Entity,
        victim: Entity,
        dmg: i32,
        silence_ticks: u32,
    ) {
        self.hits.push_back(Hit::spell_damage(
            Some(caster),
            dotaoss_core::Credit::Ability(AbilityId::RESONANT_PULSE),
            victim,
            dmg,
            DamageKind::Magical,
        ));
        if silence_ticks > 0 && !self.blocks_instant_effect(victim, false) {
            self.put_stat_modifier(
                victim,
                Modifier::new(
                    ModifierKind::Marker {
                        effect: EffectId::RESONANT_PULSE_SILENCE,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::RESONANT_PULSE)),
                    Some(silence_ticks),
                ),
            );
        }
    }

    fn add_resonant_pulse_barrier(&mut self, caster: Entity, bonus: i32) {
        if bonus <= 0 {
            return;
        }
        if let Some(mods) = self.modifiers.get_mut(caster) {
            for h in mods.iter_mut() {
                if h.ticks_left != Some(0)
                    && let ModifierKind::Barrier {
                        effect: EffectId::RESONANT_PULSE_BARRIER,
                        remaining,
                        ..
                    } = &mut h.kind
                {
                    *remaining = remaining.saturating_add(bonus);
                }
            }
        }
    }

    fn tick_resonant_pulses(&mut self) {
        retain_state!(self.void_spirit.pulses, |wave| {
            let Some(caster_pos) = self.pos(wave.caster).filter(|_| self.alive(wave.caster)) else {
                return false;
            };
            self.advance_pulse_returns(wave, caster_pos);
            if wave.cur_radius < wave.max_radius {
                self.advance_pulse_wave(wave, caster_pos);
            }
            wave.cur_radius < wave.max_radius || !wave.returns.is_empty()
        });
    }

    fn advance_pulse_returns(&mut self, wave: &mut ResonantPulseWave, caster_pos: Vec2) {
        if !self.modifiers.get(wave.caster).is_some_and(|mods| {
            mods.active()
                .any(|held| held.kind.effect_id() == EffectId::RESONANT_PULSE_BARRIER)
        }) {
            wave.barrier_open = false;
            wave.returns.clear();
        }
        if wave.returns.is_empty() {
            return;
        }
        let data = &VOID_SPIRIT_RESONANT_PULSE_V;
        let lvl = usize::from(wave.level);
        let speed = per_tick(Fixed::from_int(self.lv_int(
            wave.caster,
            &data.return_projectile_speed,
            lvl,
        )));
        let mut arrivals = 0;
        wave.returns.retain_mut(|pos| {
            *pos = move_towards(*pos, caster_pos, speed);
            arrivals += i32::from(*pos == caster_pos);
            *pos != caster_pos
        });
        if wave.barrier_open && arrivals > 0 {
            let per_hero = self.lv_int(wave.caster, &data.absorb_per_hero_hit, lvl);
            self.add_resonant_pulse_barrier(wave.caster, arrivals * per_hero);
        }
    }

    fn advance_pulse_wave(&mut self, wave: &mut ResonantPulseWave, center: Vec2) {
        let caster = wave.caster;
        let lvl = usize::from(wave.level);
        let data = &VOID_SPIRIT_RESONANT_PULSE_V;
        let previous = wave.cur_radius;
        wave.cur_radius = (previous + wave.speed_per_tick).min(wave.max_radius);
        let dmg = self.lv_int(caster, &data.damage, lvl);
        let silence = self.lv_ticks(caster, &data.silence_duration_scepter, lvl);
        for victim in self.enemy_area_targets(
            caster,
            center,
            dotaoss_sim::game::Radius::aoe(wave.cur_radius),
            true,
        ) {
            if wave.hit.contains(&victim) {
                continue;
            }
            wave.hit.push(victim);
            self.apply_resonant_pulse_hit(caster, victim, dmg, silence);
            if wave.barrier_open
                && self.is_non_illusion_hero(victim)
                && let Some(pos) = self.pos(victim)
            {
                wave.returns.push(pos);
            }
        }
    }
}
