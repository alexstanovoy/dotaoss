//! Puck (`npc_dota_hero_puck`):
//! - Q — Illusory Orb (`puck_illusory_orb`)
//! - W — Waning Rift (`puck_waning_rift`)
//! - E — Phase Shift (`puck_phase_shift`)
//! - D — Ethereal Jaunt (`puck_ethereal_jaunt`, linked sub-ability of Illusory Orb)
//! - R — Dream Coil (`puck_dream_coil`)
//! - Innate — Puckish (`puck_puckish`)

use bota_core::heroes::puck::data::{
    PUCK_DREAM_COIL, PUCK_ILLUSORY_ORB, PUCK_PUCKISH, PUCK_WANING_RIFT,
};
use bota_core::{
    Control, Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, attack_gain, beats,
    facing_gap, facing_towards, move_towards, point_ahead, rules as r, turn_towards,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use crate::engine::{Entity, Fnv, StateHash};
use crate::game::{CooldownAdjust, InstantAttackSpec, RemovalReason, World};

/// Hard cap on active Illusory Orbs globally.
pub(crate) const MAX_ILLUSORY_ORBS: usize = 32;
/// Hard cap on active Dream Coil tethers globally.
pub(crate) const MAX_DREAM_COILS: usize = 64;

/// Active Illusory Orb linear projectile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IllusoryOrb {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub heading: Angle,
    pub end_heading: Angle,
    pub turn_rate: u16,
    pub speed_per_tick: Fixed,
    pub distance_left: Fixed,
    pub radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub vision_radius: i32,
    pub vision_ticks: u32,
    pub pulse_damage: i32,
    pub pulse_interval: u32,
    pub next_pulse: u32,
    pub hit: Vec<Entity>,
}

/// Active Dream Coil leash tether on one enemy hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PuckState {
    pub orbs: Vec<IllusoryOrb>,
    pub coils: Vec<DreamCoilTether>,
}

impl StateHash for PuckState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.orbs.is_empty() && self.coils.is_empty() {
            return;
        }
        fnv.u8(0x79);
        (self.orbs.len() as u32).state_hash(fnv);
        for orb in &self.orbs {
            orb.owner.state_hash(fnv);
            orb.team.state_hash(fnv);
            orb.pos.state_hash(fnv);
            orb.heading.state_hash(fnv);
            orb.end_heading.state_hash(fnv);
            orb.turn_rate.state_hash(fnv);
            orb.speed_per_tick.state_hash(fnv);
            orb.distance_left.state_hash(fnv);
            orb.radius.state_hash(fnv);
            orb.damage.state_hash(fnv);
            orb.damage_amp_bp.state_hash(fnv);
            orb.vision_radius.state_hash(fnv);
            orb.vision_ticks.state_hash(fnv);
            orb.pulse_damage.state_hash(fnv);
            orb.pulse_interval.state_hash(fnv);
            orb.next_pulse.state_hash(fnv);
            (orb.hit.len() as u32).state_hash(fnv);
            for h in &orb.hit {
                h.state_hash(fnv);
            }
        }
        (self.coils.len() as u32).state_hash(fnv);
        for c in &self.coils {
            c.owner.state_hash(fnv);
            c.target.state_hash(fnv);
            c.center.state_hash(fnv);
            c.break_radius.state_hash(fnv);
            c.break_damage.state_hash(fnv);
            c.break_stun_ticks.state_hash(fnv);
            c.damage_amp_bp.state_hash(fnv);
            c.snapped.state_hash(fnv);
            c.attack_rate_pct.state_hash(fnv);
            c.attack_progress.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for PuckState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let e = crate::engine::Specimen::high();
        Self {
            orbs: vec![IllusoryOrb {
                owner: e,
                team: Team::Radiant,
                pos: Vec2::ZERO,
                heading: Angle::default(),
                end_heading: Angle { brads: 1000 },
                turn_rate: 20,
                speed_per_tick: Fixed::from_int(25),
                distance_left: Fixed::from_int(1000),
                radius: 225,
                damage: 70,
                damage_amp_bp: r::NOMINAL_BP,
                vision_radius: 450,
                vision_ticks: 75,
                pulse_damage: 2,
                pulse_interval: 15,
                next_pulse: 15,
                hit: vec![e],
            }],
            coils: vec![DreamCoilTether {
                owner: e,
                target: e,
                center: Vec2::ZERO,
                break_radius: 600,
                break_damage: 200,
                break_stun_ticks: 45,
                damage_amp_bp: r::NOMINAL_BP,
                snapped: true,
                attack_rate_pct: 90,
                attack_progress: 1800,
            }],
        }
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
        let d = &PUCK_PUCKISH;
        let pct = self.ab_int(unit, d, "mana_and_health_restore_pct", 0);
        let spell_mult = self.ab_int(unit, d, "dodged_spell_multiplier", 0).max(1) as u32;
        let total_pct = i64::from(pct)
            * i64::from(dodged_attacks.saturating_add(dodged_spells.saturating_mul(spell_mult)));
        if total_pct <= 0 {
            return;
        }
        let max_hp = self.stats.get(unit).map_or(0, |s| s.max_hp.to_int());
        let max_mp = self.stats.get(unit).map_or(0, |s| s.max_mana.to_int());
        let heal_hp = ((i64::from(max_hp) * total_pct) / 100).clamp(0, i64::from(i32::MAX)) as i32;
        let heal_mp = ((i64::from(max_mp) * total_pct) / 100).clamp(0, i64::from(i32::MAX)) as i32;
        if heal_hp > 0 || heal_mp > 0 {
            self.refill_pools(unit, unit, heal_hp, heal_mp);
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
        let data = &PUCK_ILLUSORY_ORB;
        let distance = self.ab_int(caster, data, "max_distance", lvl).max(1);
        let speed = self.ab_int(caster, data, "orb_speed", lvl).max(1);
        let damage = self.ab_int(caster, data, "damage", lvl);
        let interval = self.ab_ticks(caster, data, "damage_interval", lvl).max(1);
        let (heading, end_heading) = self.orb_headings(caster, from, to, drag);
        let travel_ticks = (distance as u32 * r::TICKS_PER_SECOND)
            .div_ceil(speed as u32)
            .max(1);
        let turn_rate = u32::from(facing_gap(heading, end_heading)).div_ceil(travel_ticks) as u16;
        if self.puck.orbs.len() >= MAX_ILLUSORY_ORBS {
            self.puck.orbs.remove(0);
        }
        let orb = IllusoryOrb {
            owner: caster,
            team: side,
            pos: from,
            heading,
            end_heading,
            turn_rate,
            speed_per_tick: Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32),
            distance_left: Fixed::from_int(distance),
            radius: self.ab_int(caster, data, "radius", lvl),
            damage,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
            vision_radius: self.ab_aoe(caster, data, "orb_vision", lvl),
            vision_ticks: self.ab_ticks(caster, data, "vision_duration", lvl),
            pulse_damage: damage * self.ab_int(caster, data, "damage_over_time_pct", lvl) / 100,
            pulse_interval: interval,
            next_pulse: self.tick + interval,
            hit: Vec::new(),
        };
        self.add_fow_viewer(side, from, orb.vision_radius, orb.vision_ticks);
        self.puck.orbs.push(orb);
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
            .map(bota_core::clamp_to_map)
            .filter(|&end| end != to && !alt_cast);
        (heading, end.map_or(heading, |end| facing_towards(to, end)))
    }

    /// D — Ethereal Jaunt: teleports caster to its most recent active Illusory Orb and disjoints.
    pub(crate) fn cast_ethereal_jaunt(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(idx) = self.puck.orbs.iter().rposition(|o| o.owner == caster) else {
            return false;
        };
        let orb = self.puck.orbs.remove(idx);
        let landing = self.resolve_landing_for(caster, orb.pos);
        if let Some(t) = self.transform.get_mut(caster) {
            t.pos = landing.at;
        }
        self.disjoint(caster);
        true
    }

    /// W — Waning Rift: short blink (clamped to `max_distance`; stays in place if rooted/leashed)
    /// followed by AoE Magical damage and Silence.
    pub(crate) fn cast_waning_rift(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((from, to, _side)) =
            self.validate_point_cast(caster, Ab::WANING_RIFT, target, None)
        else {
            return false;
        };
        let d = &PUCK_WANING_RIFT;
        let max_dist = self.ab_int(caster, d, "max_distance", lvl);
        let radius = self.ab_int(caster, d, "radius", lvl);
        let dmg = self.ab_int(caster, d, "damage", lvl);
        let silence_ticks = self.ab_ticks(caster, d, "silence_duration", lvl);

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
            if let Some(t) = self.transform.get_mut(caster) {
                if resolved != from {
                    t.facing = bota_core::facing_towards(from, resolved);
                }
                t.pos = resolved;
            }
            resolved
        };

        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        for v in self.enemies_in_radius(caster, landing, radius, true) {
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
            self.refresh_stats_of(v);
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
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::PHASE_SHIFT,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::INVULNERABLE,
            },
            Some(caster),
            Ab::PHASE_SHIFT,
            Some(dur),
        );
        self.refresh_stats_of(caster);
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
                bota_core::kind_def(kind).structure
                    || matches!(kind, UnitKind::Ward | UnitKind::Courier)
            })
        {
            return;
        }
        let damage = self.ab_int(
            caster,
            &bota_core::heroes::puck::data::PUCK_PHASE_SHIFT,
            "shard_bonus_damage",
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
            self.refresh_stats_of(caster);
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
        let data = &PUCK_DREAM_COIL;
        let radius = self.ab_int(caster, data, "coil_radius", lvl);
        let tether = DreamCoilTether {
            owner: caster,
            target: caster,
            center,
            break_radius: self.ab_int(caster, data, "coil_break_radius", lvl),
            break_damage: self.ab_int(caster, data, "coil_break_damage", lvl),
            break_stun_ticks: self.ab_ticks(caster, data, "coil_stun_duration", lvl) as u16,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
            snapped: false,
            attack_rate_pct: self.ab_int(caster, data, "attack_rate_pct", lvl).max(0) as u32,
            attack_progress: 0,
        };
        let duration = self.ab_ticks(caster, data, "coil_duration", lvl);
        let stun = self.ab_ticks(caster, data, "stun_duration", lvl);
        let damage = self.ab_int(caster, data, "coil_initial_damage", lvl);
        for victim in self.enemies_in_radius(caster, center, radius, true) {
            if self.kind.get(victim) != Some(&UnitKind::Hero) {
                continue;
            }
            self.apply_ability_mod(
                victim,
                Mk::Stunned,
                Some(caster),
                Ab::DREAM_COIL,
                Some(stun),
            );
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
            self.refresh_stats_of(victim);
        }
        true
    }

    fn add_dream_coil(&mut self, coil: DreamCoilTether, duration: u32) {
        if let Some(index) = self
            .puck
            .coils
            .iter()
            .position(|old| old.target == coil.target)
        {
            let old = self.puck.coils.remove(index);
            self.remove_coil_modifier(old, RemovalReason::Replaced);
        }
        if self.puck.coils.len() == MAX_DREAM_COILS {
            let old = self.puck.coils.remove(0);
            self.remove_coil_modifier(old, RemovalReason::Consumed);
        }
        self.apply_ability_mod(
            coil.target,
            Mk::StatMod {
                effect: Ef::DREAM_COIL,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::LEASHED,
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
        self.puck
            .coils
            .retain(|coil| coil.target != unit || !coil.owns_modifier(modifier));
    }

    fn has_coil_modifier(&self, coil: DreamCoilTether) -> bool {
        self.modifiers
            .get(coil.target)
            .is_some_and(|mods| mods.active().any(|held| coil.owns_modifier(held)))
    }

    fn remove_coil_modifier(&mut self, coil: DreamCoilTether, reason: RemovalReason) {
        if self.remove_modifiers_where(coil.target, reason, |held| coil.owns_modifier(held)) > 0 {
            self.refresh_stats_of(coil.target);
        }
    }

    pub(crate) fn tick_puck(&mut self) {
        let mut orbs = std::mem::take(&mut self.puck.orbs);
        orbs.retain_mut(|orb| self.advance_illusory_orb(orb));
        self.puck.orbs = orbs;

        let mut coils = std::mem::take(&mut self.puck.coils);
        coils.retain_mut(|coil| self.advance_dream_coil(coil));
        self.puck.coils = coils;
    }

    fn advance_illusory_orb(&mut self, orb: &mut IllusoryOrb) -> bool {
        let step = orb.speed_per_tick.min(orb.distance_left);
        orb.pos = point_ahead(orb.pos, orb.heading, step);
        orb.heading = turn_towards(orb.heading, orb.end_heading, orb.turn_rate);
        orb.distance_left -= step;
        // Neighboring samples overlap even at full speed. Keep sight briefly after the orb passes.
        if self.tick.is_multiple_of(3) || orb.distance_left <= Fixed::ZERO {
            self.add_fow_viewer(orb.team, orb.pos, orb.vision_radius, orb.vision_ticks);
        }
        let pulse = self.tick >= orb.next_pulse;
        if pulse {
            orb.next_pulse = self.tick + orb.pulse_interval;
        }
        for victim in self.enemies_in_radius(orb.owner, orb.pos, orb.radius, true) {
            if !orb.hit.contains(&victim) {
                orb.hit.push(victim);
                self.orb_hit(orb, victim, orb.damage);
            }
            if pulse {
                self.orb_hit(orb, victim, orb.pulse_damage);
            }
        }
        orb.distance_left > Fixed::ZERO
    }

    fn orb_hit(&mut self, orb: &IllusoryOrb, victim: Entity, damage: i32) {
        if damage > 0 {
            self.push_spell_hit(
                Some(orb.owner),
                Ab::ILLUSORY_ORB,
                victim,
                damage,
                Dk::Magical,
                orb.damage_amp_bp,
            );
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
        self.refresh_stats_of(coil.target);
    }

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
            self.perform_instant_attack(InstantAttackSpec::with_procs(coil.owner, coil.target));
        }
    }

    /// Lifecycle teardown for Puck state on death, reset, and despawn.
    pub(crate) fn teardown_puck(&mut self, entity: Entity, full: bool) {
        self.phase_shift_ends(entity, Target::None);
        if full {
            self.puck.orbs.retain(|orb| orb.owner != entity);
        }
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
