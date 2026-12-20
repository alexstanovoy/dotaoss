//! Puck (`npc_dota_hero_puck`):
//! - Q — Illusory Orb (`puck_illusory_orb`)
//! - W — Waning Rift (`puck_waning_rift`)
//! - E — Phase Shift (`puck_phase_shift`)
//! - D — Ethereal Jaunt (`puck_ethereal_jaunt`, linked sub-ability of Illusory Orb)
//! - R — Dream Coil (`puck_dream_coil`)
//! - Innate — Puckish (`puck_puckish`)

use dotaoss_core::{
    Control, ModFlags, ModifierKind as Mk, StatDelta, attack_gain, beats, facing_gap,
    facing_towards, move_towards, rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, RelocationCause,
    Target, UnitKind, Vec2,
};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{
    CooldownAdjust, GroundWave, InstantAttackSpec, OrbFlight, RemovalReason, WavePayload,
    WaveShape, World,
};
use dotaoss_core::heroes::puck::data::{
    PUCK_DREAM_COIL_V, PUCK_ILLUSORY_ORB_V, PUCK_PHASE_SHIFT_V, PUCK_PUCKISH_V, PUCK_WANING_RIFT_V,
};

/// Hard cap on active Dream Coil tethers globally.
pub(crate) const MAX_DREAM_COILS: usize = 64;

/// Active Dream Coil leash tether on one enemy hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DreamCoilTether {
    pub owner: Entity,
    pub target: Entity,
    pub center: Vec2,
    pub break_radius: i32,
    pub break_damage: i32,
    pub break_stun_ticks: u16,
    pub damage_amp_bp: i32,
    pub snapped: bool,
    pub attack_rate_pct: u32,
    pub attack_progress: u64,
}

/// Runtime state for Puck abilities. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0x79)]
pub struct PuckState {
    pub coils: Vec<DreamCoilTether>,
}

impl PuckState {
    pub fn is_idle(&self) -> bool {
        self.coils.is_empty()
    }
}

impl World {
    /// Innate — Puckish: restores HP & Mana whenever a unit with `PUCKISH` disjoints
    /// enemy attack or spell projectiles (respects Break & illusion safety).
    pub(crate) fn on_disjoint_puckish(
        &mut self,
        unit: Entity,
        dodged_attacks: u32,
        dodged_spells: u32,
    ) {
        if (dodged_attacks == 0 && dodged_spells == 0)
            || !self.alive(unit)
            || self.wears_illusion(unit)
            || self.broken(unit)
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
    pub(crate) fn cast_illusory_orb(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let (aim, drag) = match target {
            Target::Pos(at) => (at, None),
            Target::Vector { start, end } => (start, Some(end)),
            _ => return false,
        };
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::ILLUSORY_ORB, Target::Pos(aim), None)
        else {
            return false;
        };
        let data = &PUCK_ILLUSORY_ORB_V;
        let base_distance = self.lv_int(caster, &data.max_distance, lvl).max(1);
        let speed = self.lv_int(caster, &data.orb_speed, lvl).max(1);
        let damage = self.lv_int(caster, &data.damage, lvl);
        let interval = self.lv_ticks(caster, &data.damage_interval, lvl).max(1);
        let (heading, end_heading) = self.orb_headings(caster, from, to, drag);
        let curve_bonus_pct = if heading != end_heading {
            self.lv_int(caster, &data.curve_orb_duration_multiplier, lvl)
                .max(0)
        } else {
            0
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
                damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
                vision_ticks,
                pulse_damage_pct: self.lv_int(caster, &data.damage_over_time_pct, lvl),
                pulse_interval: interval,
                next_pulse: self.tick + interval,
            }),
        );
        wave.vision_radius = self.lv_aoe(caster, &data.orb_vision, lvl);
        self.add_fow_viewer(side, from, wave.vision_radius, vision_ticks);
        self.spawn_ground_wave(heading, side, wave);
        true
    }

    fn orb_headings(
        &self,
        caster: Entity,
        from: Vec2,
        to: Vec2,
        drag: Option<Vec2>,
    ) -> (Angle, Angle) {
        let facing = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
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
    pub(crate) fn cast_ethereal_jaunt(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some((orb, aim)) = self
            .latest_illusory_orb(caster)
            .and_then(|orb| Some((orb, self.pos(orb)?)))
        else {
            return false;
        };
        if self
            .land_teleport(caster, aim, super::teleport::TeleportKind::Spell)
            .is_none()
        {
            return false;
        }
        self.discard(orb);
        true
    }

    pub(crate) fn latest_illusory_orb(&self, caster: Entity) -> Option<Entity> {
        self.ground_wave
            .iter()
            .filter(|(_, wave)| wave.owner == caster && matches!(wave.payload, WavePayload::Orb(_)))
            .max_by_key(|(orb, wave)| (wave.launch_at, orb.index().0))
            .map(|(orb, _)| orb)
    }

    /// W — Waning Rift: short blink (clamped to `max_distance`; stays in place if rooted/leashed)
    /// followed by AoE Magical damage and Silence.
    pub(crate) fn cast_waning_rift(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((from, to, _side)) =
            self.validate_point_cast(caster, Ab::WANING_RIFT, target, None)
        else {
            return false;
        };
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
            let resolved = self.resolve_landing_for(caster, aim).at;
            self.place_unit(caster, resolved, RelocationCause::Blink);
            if let Some(t) = self.transform.get_mut(caster)
                && resolved != from
            {
                t.facing = dotaoss_core::facing_towards(from, resolved);
            }
            resolved
        };

        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        for v in self.enemy_area_targets(caster, landing, crate::game::Radius::aoe(radius), true) {
            self.apply_ability_mod(
                v,
                Mk::Control {
                    control: Control::Silence,
                    effect: Ef::SILENCED,
                },
                Some(caster),
                Ab::WANING_RIFT,
                Some(silence_ticks),
            );
            self.push_spell_hit(Some(caster), Ab::WANING_RIFT, v, dmg, Dk::Magical, amp);
            self.ensure_stats(v);
        }
        true
    }

    /// E — Phase Shift: begins channeled self-banish, disjoints projectiles immediately,
    /// and with Shard attacks all nearby visible enemies within attack range.
    pub(crate) fn phase_shift_begins(
        &mut self,
        caster: Entity,
        _target: Target,
    ) -> Option<CooldownAdjust> {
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
        self.apply_ability_stat_mod(
            caster,
            Mk::state(Ef::PHASE_SHIFT, ModFlags::NONE),
            Some(caster),
            Ab::PHASE_SHIFT,
            Some(dur),
        );
        Some(CooldownAdjust::None)
    }

    pub(super) fn phase_shift_attack_rider(
        &self,
        caster: Entity,
        target: Entity,
        stats: &crate::game::Stats,
        riders: &mut crate::game::Riders,
    ) {
        let level = self.carried_level(caster, Ab::PHASE_SHIFT);
        if level == 0
            || !self.has_shard(caster)
            || self.wears_illusion(caster)
            || !self.foes(caster, target)
            || self.kind.get(target).is_none_or(|&kind| {
                dotaoss_core::kind_def(kind).structure
                    || matches!(kind, UnitKind::Ward | UnitKind::Courier)
            })
        {
            return;
        }
        let damage = self.lv_int(
            caster,
            &PUCK_PHASE_SHIFT_V.shard_bonus_damage,
            usize::from(level - 1),
        );
        riders.add(crate::game::Rider {
            inflictor: Inflictor::Ability(Ab::PHASE_SHIFT),
            kind: crate::game::RiderKind::Magic {
                damage,
                amp_bp: stats.attack_rider_amp_bp(Dk::Magical),
            },
        });
    }

    fn phase_shift_attacks(&mut self, caster: Entity) {
        if !self.has_shard(caster) || self.wears_illusion(caster) {
            return;
        }
        let (Some(pos), Some(stats)) = (self.pos(caster), self.stats.get(caster)) else {
            return;
        };
        let reach = stats.attack_range;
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
            self.perform_instant_attack(InstantAttackSpec::with_procs(caster, victim));
        }
    }

    /// Per-tick channel check for Phase Shift: keeps running while the Phase Shift modifier holds.
    pub(crate) fn phase_shift_holds(&mut self, caster: Entity, _target: Target) -> bool {
        self.alive(caster)
            && self
                .modifiers
                .get(caster)
                .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::PHASE_SHIFT))
    }

    /// Ends Phase Shift on cancel, completion, or death.
    pub(crate) fn phase_shift_ends(&mut self, caster: Entity, _target: Target) {
        if self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::PHASE_SHIFT
        }) > 0
        {
            self.ensure_stats(caster);
        }
    }

    /// Dream Coil hits enemy heroes and tethers each to its own leash modifier.
    pub(crate) fn cast_dream_coil(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let range = self.ability_cast_range(caster, Ab::DREAM_COIL, (lvl + 1) as u8, false);
        let Some((_, center, _)) =
            self.validate_point_cast(caster, Ab::DREAM_COIL, target, Some(range))
        else {
            return false;
        };
        let data = &PUCK_DREAM_COIL_V;
        let radius = self.lv_int(caster, &data.coil_radius, lvl);
        let tether = DreamCoilTether {
            owner: caster,
            target: caster,
            center,
            break_radius: self.lv_int(caster, &data.coil_break_radius, lvl),
            break_damage: self.lv_int(caster, &data.coil_break_damage, lvl),
            break_stun_ticks: self.lv_ticks(caster, &data.coil_stun_duration, lvl) as u16,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
            snapped: false,
            attack_rate_pct: self.lv_int(caster, &data.attack_rate_pct, lvl).max(0) as u32,
            attack_progress: 0,
        };
        let duration = self.lv_ticks(caster, &data.coil_duration, lvl);
        let damage = self.lv_int(caster, &data.coil_initial_damage, lvl);
        for victim in
            self.enemy_area_targets(caster, center, crate::game::Radius::aoe(radius), true)
        {
            if self.kind.get(victim) != Some(&UnitKind::Hero) {
                continue;
            }
            self.add_dream_coil(
                DreamCoilTether {
                    target: victim,
                    ..tether
                },
                duration,
            );
            self.push_spell_hit(
                Some(caster),
                Ab::DREAM_COIL,
                victim,
                damage,
                Dk::Magical,
                tether.damage_amp_bp,
            );
            self.ensure_stats(victim);
        }
        true
    }

    fn add_dream_coil(&mut self, coil: DreamCoilTether, duration: u32) {
        if self.puck.coils.len() == MAX_DREAM_COILS {
            let old = self.puck.coils.remove(0);
            self.remove_coil_modifier(old, RemovalReason::Consumed);
        }
        self.apply_ability_mod(
            coil.target,
            Mk::StatMod {
                effect: Ef::DREAM_COIL,
                stackable: true,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(coil.owner),
            Ab::DREAM_COIL,
            Some(duration),
        );
        if self.has_coil_modifier(coil) {
            self.puck.coils.push(coil);
        }
    }

    pub(super) fn on_dream_coil_removed(&mut self, unit: Entity, modifier: &crate::game::Modifier) {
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
    pub(crate) fn tick_puck(&mut self) {
        let mut coils = std::mem::take(&mut self.puck.coils);
        coils.retain_mut(|coil| self.advance_dream_coil(coil));
        self.puck.coils = coils;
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
        self.apply_ability_mod(
            coil.target,
            Mk::Control {
                control: Control::Stun,
                effect: Ef::DREAM_COIL_BREAK_STUN,
            },
            Some(coil.owner),
            Ab::DREAM_COIL,
            Some(u32::from(coil.break_stun_ticks)),
        );
        self.push_spell_hit(
            Some(coil.owner),
            Ab::DREAM_COIL,
            coil.target,
            coil.break_damage,
            Dk::Magical,
            coil.damage_amp_bp,
        );
        self.ensure_stats(coil.target);
    }

    /// Scepter's forced attacks retain their cadence through disables on Puck.
    fn fire_dream_coil(&mut self, coil: &mut DreamCoilTether) {
        if coil.attack_rate_pct == 0 || !self.alive(coil.owner) {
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
                ..InstantAttackSpec::with_procs(coil.owner, coil.target)
            });
        }
    }

    /// Lifecycle teardown for Puck state on death, reset, and despawn.
    #[inline(never)]
    pub(crate) fn teardown_puck(&mut self, entity: Entity, full: bool) {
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
        for coil in removed {
            self.remove_coil_modifier(coil, RemovalReason::Teardown);
        }
    }
}

impl DreamCoilTether {
    fn owns_modifier(self, held: &crate::game::Modifier) -> bool {
        held.source == Some(self.owner)
            && held.inflictor == Some(Inflictor::Ability(Ab::DREAM_COIL))
            && held.kind.effect_id()
                == if self.snapped {
                    Ef::DREAM_COIL_BREAK_STUN
                } else {
                    Ef::DREAM_COIL
                }
    }
}
