use dotaoss_core::heroes::puck::data::{
    PUCK_DREAM_COIL_V, PUCK_ILLUSORY_ORB_V, PUCK_PUCKISH_V, PUCK_WANING_RIFT_V,
};
use dotaoss_core::{
    Control, ModFlags, ModifierKind as Mk, StatDelta, attack_gain, beats, facing_gap,
    facing_towards, move_towards, rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, EffectId as Ef, Fixed, Inflictor, RelocationCause, Target, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::puck::{CurvedOrbLimit, DreamCoilTether, MAX_DREAM_COILS};
use dotaoss_sim::game::{
    CastCx, CastResult, GroundWave, InstantAttackSpec, OrbFlight, RemovalReason, WENT_OFF,
    WavePayload, WaveShape, World, retain_state,
};

#[dotaoss_derive::kit(PuckKit)]
impl World {
    /// Innate — Puckish: restores HP & Mana whenever a unit with `PUCKISH` disjoints
    /// enemy attack or spell projectiles (respects Break & illusion safety).
    pub fn on_disjoint_puckish(&mut self, unit: Entity, dodged_attacks: u32, dodged_spells: u32) {
        if (dodged_attacks == 0 && dodged_spells == 0)
            || !self.alive(unit)
            || self.wears_illusion(unit)
            || !self.passive_active(unit, Ab::PUCKISH)
            || self.carried_level(unit, Ab::PUCKISH) == 0
        {
            return;
        }
        let d = &PUCK_PUCKISH_V;
        let pct = self.lv_int(unit, &d.mana_and_health_restore_pct, 0);
        let spell_mult = self.lv_int(unit, &d.dodged_spell_multiplier, 0).max(1) as u32;
        let total_pct = i64::from(pct)
            * i64::from(dodged_attacks.saturating_add(dodged_spells.saturating_mul(spell_mult)));
        if total_pct <= 0 {
            return;
        }
        let Some(stats) = self.stats.get(unit) else {
            return;
        };
        let share = |pool: Fixed| Fixed {
            raw: (i128::from(pool.raw) * i128::from(total_pct) / 100).clamp(0, i128::from(i32::MAX))
                as i32,
        };
        let (heal_hp, heal_mp) = (share(stats.max_hp), share(stats.max_mana));
        if heal_hp > Fixed::ZERO || heal_mp > Fixed::ZERO {
            self.restore_pools_fixed(
                unit,
                unit,
                (heal_hp, heal_mp),
                Inflictor::Ability(Ab::PUCKISH),
            );
        }
    }

    /// Illusory Orb launches toward the first point and bends toward the dragged direction.
    pub fn cast_illusory_orb(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        let (aim, drag) = match target {
            Target::Pos(at) => (at, None),
            Target::Vector { start, end } => (start, Some(end)),
            _ => return None,
        };
        let (from, to, side) =
            self.validate_point_cast(caster, Ab::ILLUSORY_ORB, Target::Pos(aim), None)?;
        let data = &PUCK_ILLUSORY_ORB_V;
        let base_distance = self.lv_int(caster, &data.max_distance, lvl).max(1);
        let speed = self.lv_int(caster, &data.orb_speed, lvl).max(1);
        let damage = self.lv_int(caster, &data.damage, lvl);
        let interval = self.lv_ticks(caster, &data.damage_interval, lvl).max(1);
        let (heading, end_heading) = self.orb_headings(caster, from, to, drag);
        let curved = heading != end_heading;
        let curve_bonus_pct = if curved {
            self.lv_int(caster, &data.curve_orb_duration_multiplier, lvl)
                .max(0)
        } else {
            0
        };
        // Unmeasured constant-speed approximation for curved Illusory Orb's non-uniform spline
        // acceleration (`curve_orb_max_acceleration` / `curve_strength`): scaling speed by
        // `1 / (1 + curve_orb_pullback_bonus_launch_speed)` (0.8x = 600 u/s) keeps curved flight
        // inside the 1950u range cap for ~3.3s until live curved-arc speed is measured directly.
        let speed = if curved {
            let slow_milli = self
                .lv(caster, &data.curve_orb_pullback_bonus_launch_speed, lvl)
                .0
                .max(0);
            (i64::from(speed) * 1000 / i64::from(1000 + slow_milli)).max(1) as i32
        } else {
            speed
        };
        let distance =
            (i64::from(base_distance) * i64::from(100 + curve_bonus_pct) / 100).max(1) as i32;
        let travel_ticks = (distance as u32 * r::TICKS_PER_SECOND)
            .div_ceil(speed as u32)
            .max(1);
        let turn_rate = u32::from(facing_gap(heading, end_heading)).div_ceil(travel_ticks) as u16;
        let vision_ticks = self.lv_ticks(caster, &data.vision_duration, lvl);
        let mut wave = GroundWave::new(
            caster,
            from,
            (0, 0),
            distance,
            speed,
            WaveShape::ExpandingCone {
                start_radius: self.lv_aoe(caster, &data.radius, lvl),
                end_radius: self.lv_aoe(caster, &data.radius, lvl),
            },
            WavePayload::Orb(OrbFlight {
                end_heading,
                turn_rate,
                damage,
                vision_ticks,
                pulse_damage_pct: self.lv_int(caster, &data.damage_over_time_pct, lvl),
                pulse_interval: interval,
                next_pulse: self.tick,
            }),
        );
        wave.vision_radius = self.lv_aoe(caster, &data.orb_vision, lvl);
        self.add_fow_viewer(side, from, wave.vision_radius, vision_ticks);
        let orb = self.spawn_ground_wave(heading, side, wave);
        if heading != end_heading {
            self.puck.curved_orbs.push(CurvedOrbLimit {
                orb,
                origin: from,
                max_range: base_distance,
            });
        }
        WENT_OFF
    }

    fn orb_headings(
        &self,
        caster: Entity,
        from: Vec2,
        to: Vec2,
        drag: Option<Vec2>,
    ) -> (Angle, Angle) {
        let facing = self.facing_of(caster);
        let alt_cast = self.abilities.get(caster).is_some_and(|book| {
            book.slots
                .iter()
                .any(|slot| slot.id == Ab::ILLUSORY_ORB && slot.auto_cast)
        });
        let heading = if from == to {
            facing
        } else {
            facing_towards(from, to)
        };
        let end = drag
            .map(dotaoss_core::clamp_to_map)
            .filter(|&end| end != to && !alt_cast);
        (heading, end.map_or(heading, |end| facing_towards(to, end)))
    }

    /// D — Ethereal Jaunt: teleports caster to its most recent active Illusory Orb and disjoints.
    pub fn cast_ethereal_jaunt(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.alive(caster) {
            return None;
        }
        let (orb, aim) = self
            .latest_illusory_orb(caster)
            .and_then(|orb| Some((orb, self.pos(orb)?)))?;
        self.land_teleport(
            caster,
            aim,
            dotaoss_sim::game::systems::teleport::TeleportKind::Spell,
        )?;
        self.discard(orb);
        WENT_OFF
    }

    pub fn latest_illusory_orb(&self, caster: Entity) -> Option<Entity> {
        self.ground_wave
            .iter()
            .filter(|(_, wave)| wave.owner == caster && matches!(wave.payload, WavePayload::Orb(_)))
            .max_by_key(|(orb, wave)| (wave.launch_at, orb.index().0))
            .map(|(orb, _)| orb)
    }

    /// W — Waning Rift: short blink (clamped to `max_distance`; stays in place if rooted/leashed)
    /// followed by AoE Magical damage and Silence.
    pub fn cast_waning_rift(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let (from, to, _side) = self.point_aimed(cast)?;
        let d = &PUCK_WANING_RIFT_V;
        let max_dist = self.reach_of(caster, self.lv_int(caster, &d.max_distance, lvl));
        let radius = self.lv_int(caster, &d.radius, lvl);
        let dmg = self.lv_int(caster, &d.damage, lvl);
        let silence_ticks = self.lv_ticks(caster, &d.silence_duration, lvl);

        let landing = if self.rooted(caster) || self.leashed(caster) || max_dist <= 0 {
            from
        } else {
            let max_r = r::units(max_dist);
            let aim = if from.within(to, max_r) {
                to
            } else {
                move_towards(from, to, max_r)
            };
            let resolved = self.settle_landing_for(caster, aim).at;
            self.place_unit(caster, resolved, RelocationCause::Blink);
            if let Some(t) = self.transform.get_mut(caster)
                && resolved != from
            {
                t.facing = dotaoss_core::facing_towards(from, resolved);
            }
            resolved
        };

        for v in self.enemy_area_targets(
            caster,
            landing,
            dotaoss_sim::game::Radius::aoe(radius),
            true,
        ) {
            self.lay_mod(
                v,
                Mk::Control {
                    control: Control::Silence,
                    effect: Ef::SILENCED,
                },
                caster,
                Ab::WANING_RIFT,
                silence_ticks,
            );
            self.magic_hit(caster, Ab::WANING_RIFT, v, dmg);
            self.ensure_stats(v);
        }
        WENT_OFF
    }

    /// E — Phase Shift: begins channeled self-banish, disjoints projectiles immediately,
    /// and with Shard attacks all nearby visible enemies within attack range.
    pub fn phase_shift_begins(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.alive(caster) {
            return None;
        }
        let dur = self.ability_duration(
            caster,
            Ab::PHASE_SHIFT,
            self.carried_level(caster, Ab::PHASE_SHIFT),
        );
        self.disjoint(caster);
        self.phase_shift_attacks(caster);
        self.lay_stat_mod(
            caster,
            Mk::state(Ef::PHASE_SHIFT, ModFlags::NONE),
            caster,
            Ab::PHASE_SHIFT,
            dur,
        );
        WENT_OFF
    }

    fn phase_shift_attacks(&mut self, caster: Entity) {
        if !self.has_shard(caster) || self.wears_illusion(caster) {
            return;
        }
        let (Some(pos), Some(stats)) = (self.pos(caster), self.stats.get(caster)) else {
            return;
        };
        let reach = stats.attack_range;
        let projectile_speed = stats.projectile_speed;
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        let victims: Vec<_> = self
            .entities
            .iter()
            .filter(|&victim| {
                self.valid_area_enemy(side, victim, true)
                    && self.pos(victim).is_some_and(|at| pos.within(at, reach))
                    && self.can_see_of(caster, victim)
            })
            .collect();
        for victim in victims {
            self.perform_instant_attack(InstantAttackSpec {
                projectile_origin: Some(pos),
                projectile_speed,
                ..InstantAttackSpec::with_procs(
                    caster,
                    victim,
                    dotaoss_core::Credit::Ability(Ab::PHASE_SHIFT),
                )
            });
        }
    }

    /// Per-tick channel check for Phase Shift: keeps running while the Phase Shift modifier holds.
    pub fn phase_shift_holds(&mut self, caster: Entity, _target: Target) -> bool {
        self.alive(caster)
            && self
                .modifiers
                .get(caster)
                .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::PHASE_SHIFT))
    }

    /// Ends Phase Shift on cancel, completion, or death.
    pub fn phase_shift_ends(&mut self, caster: Entity, _target: Target) {
        if self.remove_effect(caster, RemovalReason::Consumed, Ef::PHASE_SHIFT) > 0 {
            self.ensure_stats(caster);
        }
    }

    /// Dream Coil hits enemy heroes and tethers each to its own leash modifier.
    pub fn cast_dream_coil(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        let range = self.ability_cast_range(caster, Ab::DREAM_COIL, (lvl + 1) as u8, false);
        let (_, center, _) =
            self.validate_point_cast(caster, Ab::DREAM_COIL, target, Some(range))?;
        let data = &PUCK_DREAM_COIL_V;
        let radius = self.lv_int(caster, &data.coil_radius, lvl);
        let tether = DreamCoilTether {
            owner: caster,
            target: caster,
            center,
            break_radius: self.lv_int(caster, &data.coil_break_radius, lvl),
            break_damage: self.lv_int(caster, &data.coil_break_damage, lvl),
            break_stun_ticks: self.lv_ticks(caster, &data.coil_stun_duration, lvl) as u16,
            snapped: false,
            attack_rate_pct: self.lv_int(caster, &data.attack_rate_pct, lvl).max(0) as u32,
            attack_progress: 0,
        };
        let duration = self.lv_ticks(caster, &data.coil_duration, lvl);
        let damage = self.lv_int(caster, &data.coil_initial_damage, lvl);
        for victim in
            self.enemy_area_targets(caster, center, dotaoss_sim::game::Radius::aoe(radius), true)
        {
            if !self.is_hero_or_creep_hero(victim) {
                continue;
            }
            self.add_dream_coil(
                DreamCoilTether {
                    target: victim,
                    ..tether
                },
                duration,
            );
            self.magic_hit(caster, Ab::DREAM_COIL, victim, damage);
            self.ensure_stats(victim);
        }
        WENT_OFF
    }

    fn add_dream_coil(&mut self, coil: DreamCoilTether, duration: u32) {
        if self.puck.coils.len() == MAX_DREAM_COILS {
            let old = self.puck.coils.remove(0);
            self.remove_coil_modifier(old, RemovalReason::Consumed);
        }
        self.lay_mod(
            coil.target,
            Mk::stat_mod_stackable(Ef::DREAM_COIL, StatDelta::ZERO, ModFlags::NONE),
            coil.owner,
            Ab::DREAM_COIL,
            duration,
        );
        if self.has_coil_modifier(coil) {
            self.puck.coils.push(coil);
        }
    }

    pub fn on_dream_coil_removed(&mut self, unit: Entity, modifier: &dotaoss_sim::game::Modifier) {
        if let Some(index) = self
            .puck
            .coils
            .iter()
            .position(|coil| coil.target == unit && coil.owns_modifier(modifier))
        {
            self.puck.coils.remove(index);
        }
    }

    fn has_coil_modifier(&self, coil: DreamCoilTether) -> bool {
        self.modifiers
            .get(coil.target)
            .is_some_and(|mods| mods.active().any(|held| coil.owns_modifier(held)))
    }

    fn remove_coil_modifier(&mut self, coil: DreamCoilTether, reason: RemovalReason) {
        let mut removed = false;
        if self.remove_modifiers_where(coil.target, reason, |held| {
            if !removed && coil.owns_modifier(held) {
                removed = true;
                true
            } else {
                false
            }
        }) > 0
        {
            self.ensure_stats(coil.target);
        }
    }

    #[inline(never)]
    pub fn tick_puck(&mut self) {
        self.tick_puck_curved_orbs();
        retain_state!(self.puck.coils, |coil| self.advance_dream_coil(coil));
    }

    fn tick_puck_curved_orbs(&mut self) {
        if self.puck.curved_orbs.is_empty() {
            return;
        }
        let mut expired = Vec::new();
        self.puck.curved_orbs.retain(|limit| {
            if !self.ground_wave.contains(limit.orb) {
                return false;
            }
            if self
                .transform
                .get(limit.orb)
                .is_some_and(|t| !t.pos.within(limit.origin, r::units(limit.max_range)))
            {
                expired.push(limit.orb);
                return false;
            }
            true
        });
        for orb in expired {
            self.discard(orb);
        }
    }

    fn advance_dream_coil(&mut self, coil: &mut DreamCoilTether) -> bool {
        if !self.alive(coil.target) || !self.has_coil_modifier(*coil) {
            return false;
        }
        if self.is_out_of_world(coil.target) {
            return true;
        }
        if !coil.snapped
            && self
                .pos(coil.target)
                .is_some_and(|pos| !pos.within(coil.center, r::units(coil.break_radius)))
        {
            self.snap_dream_coil(coil);
        }
        if coil.snapped && coil.attack_rate_pct == 0 {
            return false;
        }
        self.fire_dream_coil(coil);
        self.has_coil_modifier(*coil)
    }

    fn snap_dream_coil(&mut self, coil: &mut DreamCoilTether) {
        self.remove_coil_modifier(*coil, RemovalReason::Consumed);
        coil.snapped = true;
        self.lay_mod(
            coil.target,
            Mk::Control {
                control: Control::Stun,
                effect: Ef::DREAM_COIL_BREAK_STUN,
            },
            coil.owner,
            Ab::DREAM_COIL,
            u32::from(coil.break_stun_ticks),
        );
        self.magic_hit(coil.owner, Ab::DREAM_COIL, coil.target, coil.break_damage);
        self.ensure_stats(coil.target);
    }

    /// Scepter's forced attacks retain their cadence through disables on Puck, fog, and its death,
    /// skipping only invisible targets that Puck's side does not detect with True Sight.
    fn fire_dream_coil(&mut self, coil: &mut DreamCoilTether) {
        let hidden_invis = self.stats.get(coil.target).is_some_and(|stats| stats.hides)
            && !self.can_see_of(coil.owner, coil.target);
        if coil.attack_rate_pct == 0 || hidden_invis {
            return;
        }
        let Some(stats) = self.stats.get(coil.owner) else {
            return;
        };
        let interval = u64::from(beats(stats.attack_time).max(1)) * 100;
        coil.attack_progress +=
            u64::from(attack_gain(stats.attack_speed)) * u64::from(coil.attack_rate_pct);
        if coil.attack_progress >= interval {
            coil.attack_progress %= interval;
            let projectile_speed = stats.projectile_speed;
            self.perform_instant_attack(InstantAttackSpec {
                projectile_origin: Some(coil.center),
                projectile_speed,
                ..InstantAttackSpec::with_procs(
                    coil.owner,
                    coil.target,
                    dotaoss_core::Credit::Ability(Ab::DREAM_COIL),
                )
            });
        }
    }

    /// Lifecycle teardown for Puck state on death, reset, and despawn.
    #[inline(never)]
    pub fn teardown_puck(&mut self, entity: Entity, full: bool) {
        self.phase_shift_ends(entity, Target::None);
        let mut removed = Vec::new();
        self.puck.coils.retain(|coil| {
            if coil.target == entity || (full && coil.owner == entity) {
                removed.push(*coil);
                false
            } else {
                true
            }
        });
        if full {
            let mut orbs = Vec::new();
            self.puck.curved_orbs.retain(|limit| {
                let owns = self
                    .ground_wave
                    .get(limit.orb)
                    .is_some_and(|w| w.owner == entity);
                if owns {
                    orbs.push(limit.orb);
                    false
                } else {
                    true
                }
            });
            for orb in orbs {
                self.discard(orb);
            }
        }
        for coil in removed {
            self.remove_coil_modifier(coil, RemovalReason::Teardown);
        }
    }
}
