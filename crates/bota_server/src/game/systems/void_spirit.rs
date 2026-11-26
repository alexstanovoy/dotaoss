//! Void Spirit's abilities: Intrinsic Edge (innate, in `stats.rs`), Aether Remnant,
//! Dissimilate, Resonant Pulse, and Astral Step.

use bota_core::heroes::void_spirit::data::{
    VOID_SPIRIT_AETHER_REMNANT, VOID_SPIRIT_ASTRAL_STEP, VOID_SPIRIT_DISSIMILATE,
    VOID_SPIRIT_RESONANT_PULSE,
};
use bota_core::{
    BarrierKind, Dispel as CoreDispel, ModFlags, ModifierKind, StatDelta, clamp_to_map, isqrt64,
    move_towards, per_tick, point_ahead, point_along, rules,
};
use bota_proto::{
    AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2,
};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{CooldownAdjust, Entity, Hit, InstantAttackSpec, Modifier, RemovalReason, World};

/// Global bounded cap on active Aether Remnants.
pub const MAX_AETHER_REMNANTS: usize = 24;
/// Per-hero bounded cap on concurrent Aether Remnants.
pub const MAX_AETHER_REMNANTS_PER_HERO: usize = 6;
/// Global bounded cap on active Resonant Pulse waves.
pub const MAX_RESONANT_PULSES: usize = 16;

/// An active Aether Remnant traveling to `target_pos` or watching along `gaze`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AetherRemnant {
    pub owner: Entity,
    pub level: u8,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub gaze: Angle,
    pub speed_per_tick: Fixed,
    pub arrived: bool,
    pub activate_ticks: u16,
    pub ticks_left: u16,
    pub think_acc: u16,
    pub creep_tick_acc: u16,
    pub shard: bool,
    pub watch_ticks: u16,
}

state_hash!(AetherRemnant {
    owner,
    level,
    pos,
    target_pos,
    gaze,
    speed_per_tick,
    arrived,
    activate_ticks,
    ticks_left,
    think_acc,
    creep_tick_acc,
    shard,
    watch_ticks
});

/// Active forced pull of an enemy toward an Aether Remnant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AetherPull {
    pub victim: Entity,
    pub caster: Entity,
    pub dest: Vec2,
    pub safe: Vec2,
}

state_hash!(AetherPull {
    victim,
    caster,
    dest,
    safe
});

/// Active Dissimilate banish state with steerable ground portals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DissimilateState {
    pub caster: Entity,
    pub level: u8,
    pub portals: Vec<Vec2>,
    pub chosen_idx: u8,
    pub ticks_left: u16,
}

state_hash!(DissimilateState {
    caster,
    level,
    portals,
    chosen_idx,
    ticks_left
});

/// Expanding Resonant Pulse and its returning shield charges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResonantPulseWave {
    pub caster: Entity,
    pub origin: Vec2,
    pub level: u8,
    pub cur_radius: i32,
    pub max_radius: i32,
    pub speed_per_tick: i32,
    pub hit: Vec<Entity>,
    barrier_open: bool,
    returns: Vec<Vec2>,
}

state_hash!(ResonantPulseWave {
    caster,
    origin,
    level,
    cur_radius,
    max_radius,
    speed_per_tick,
    hit,
    barrier_open,
    returns
});

/// Indexes targets for full caster teardown. The mark itself is a modifier on the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AstralMarkTarget {
    pub victim: Entity,
    pub caster: Entity,
}

state_hash!(AstralMarkTarget { victim, caster });

/// Match-scoped Void Spirit runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoidSpiritState {
    pub remnants: Vec<AetherRemnant>,
    pub pulls: Vec<AetherPull>,
    pub dissimilates: Vec<DissimilateState>,
    pub pulses: Vec<ResonantPulseWave>,
    pub astral_marks: Vec<AstralMarkTarget>,
}

impl StateHash for VoidSpiritState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.remnants.is_empty()
            && self.pulls.is_empty()
            && self.dissimilates.is_empty()
            && self.pulses.is_empty()
            && self.astral_marks.is_empty()
        {
            return;
        }
        fnv.u8(0x2f);
        self.remnants.state_hash(fnv);
        self.pulls.state_hash(fnv);
        self.dissimilates.state_hash(fnv);
        self.pulses.state_hash(fnv);
        self.astral_marks.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for VoidSpiritState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            remnants: vec![AetherRemnant {
                owner: crate::engine::Specimen::low(),
                level: 3,
                pos: Vec2::ZERO,
                target_pos: Vec2::from_ints(300, 0),
                gaze: Angle { brads: 1000 },
                speed_per_tick: Fixed::from_int(30),
                arrived: true,
                activate_ticks: 0,
                ticks_left: 400,
                think_acc: 0,
                creep_tick_acc: 0,
                shard: true,
                watch_ticks: 18,
            }],
            pulls: vec![AetherPull {
                victim: crate::engine::Specimen::high(),
                caster: crate::engine::Specimen::low(),
                dest: Vec2::ZERO,
                safe: Vec2::from_ints(15, 20),
            }],
            dissimilates: vec![DissimilateState {
                caster: crate::engine::Specimen::low(),
                level: 3,
                portals: vec![Vec2::ZERO],
                chosen_idx: 0,
                ticks_left: 33,
            }],
            pulses: vec![ResonantPulseWave {
                caster: crate::engine::Specimen::low(),
                level: 3,
                origin: Vec2::from_ints(40, 50),
                cur_radius: 100,
                max_radius: 500,
                speed_per_tick: 40,
                hit: vec![crate::engine::Specimen::high()],
                barrier_open: true,
                returns: vec![Vec2::from_ints(120, 150)],
            }],
            astral_marks: vec![AstralMarkTarget {
                victim: crate::engine::Specimen::high(),
                caster: crate::engine::Specimen::low(),
            }],
        }
    }
}

fn dissimilate_portals(origin: Vec2, facing: Angle, radius: i32, outer: bool) -> Vec<Vec2> {
    let data = &VOID_SPIRIT_DISSIMILATE;
    let spokes = data.value("portals_per_ring").first().int().clamp(0, 6);
    let degrees = data.value("angle_per_ring_portal").first().int();
    let mut portals = vec![origin];
    // Both rings use the caster's facing and the same spokes. The outer ring doubles the radius.
    for distance in [radius, radius * 2]
        .into_iter()
        .take(if outer { 2 } else { 1 })
    {
        for spoke in 0..spokes {
            let offset = (spoke * degrees * 65_536 + 180) / 360;
            let angle = Angle {
                brads: facing.brads.wrapping_add(offset as u16),
            };
            portals.push(clamp_to_map(point_ahead(
                origin,
                angle,
                Fixed::from_int(distance),
            )));
        }
    }
    portals
}

impl World {
    /// Steers Void Spirit's active Dissimilate exit portal to the portal nearest `pos`.
    pub(crate) fn steer_dissimilate(&mut self, unit: Entity, pos: Vec2) -> bool {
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
    pub(crate) fn cast_aether_remnant(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Target::Vector { start, end } = target else {
            return false;
        };
        let Some((origin, aim, _)) =
            self.validate_point_cast(caster, AbilityId::AETHER_REMNANT, Target::Pos(start), None)
        else {
            return false;
        };
        let gaze = bota_core::facing_towards(start, end);
        let idx = level.min(3);
        let data = &VOID_SPIRIT_AETHER_REMNANT;
        let speed = self.ab_int(caster, data, "projectile_speed", idx).max(100);
        let act_ticks = self
            .ab_ticks(caster, data, "activation_delay", idx)
            .clamp(0, u32::from(u16::MAX)) as u16;
        let dur = self
            .ab_ticks(caster, data, "duration", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let shard = self.ab_int(caster, data, "pierces_creeps", idx) > 0;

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
        if self.void_spirit.remnants.len() >= MAX_AETHER_REMNANTS {
            self.void_spirit.remnants.remove(0);
        }
        self.void_spirit.remnants.push(AetherRemnant {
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
        });
        true
    }

    /// W — Dissimilate: banishes Void Spirit into 7 (or 13 with L20R) ground portals, letting the
    /// player steer exit via Move orders, then emerges dealing AoE Magical damage (and L25L root).
    pub(crate) fn cast_dissimilate(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) || self.rooted(caster) || self.leashed(caster) {
            return false;
        }
        let Some(origin) = self.pos(caster) else {
            return false;
        };
        let idx = level.min(3);
        let data = &VOID_SPIRIT_DISSIMILATE;
        let phase_ticks = self
            .ab_ticks(caster, data, "phase_duration", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let ring_offset = self.ab_aoe(caster, data, "first_ring_distance_offset", idx);
        let has_outer = self.ab_int(caster, data, "has_outer_ring", idx) > 0;

        let facing = self
            .transform
            .get(caster)
            .map_or(Angle { brads: 0 }, |tr| tr.facing);
        let portals = dissimilate_portals(origin, facing, ring_offset, has_outer);

        self.disjoint(caster);
        self.put_modifier(
            caster,
            Modifier::new(
                ModifierKind::StatMod {
                    effect: EffectId::DISSIMILATE_PHASE,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::INVULNERABLE.and(ModFlags::PHASED),
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::DISSIMILATE)),
                Some(u32::from(phase_ticks) + 2),
            ),
        );
        self.refresh_stats_of(caster);

        self.void_spirit.dissimilates.retain(|d| d.caster != caster);
        self.void_spirit.dissimilates.push(DissimilateState {
            caster,
            level: idx as u8,
            portals,
            chosen_idx: 0,
            ticks_left: phase_ticks,
        });
        true
    }

    /// E — Resonant Pulse: emits an expanding Magical pulse and grants a Physical damage barrier
    /// scaled by each enemy hero hit (Scepter adds 2 charges and silences hit enemies).
    pub(crate) fn cast_resonant_pulse(
        &mut self,
        caster: Entity,
        level: usize,
    ) -> Option<CooldownAdjust> {
        if !self.alive(caster) {
            return None;
        }
        let origin = self.pos(caster)?;
        let idx = level.min(3);
        let data = &VOID_SPIRIT_RESONANT_PULSE;
        let max_charges = self.ab_int(caster, data, "max_charges", idx);
        let adjust = if max_charges > 0 {
            self.consume_ability_charge(caster, AbilityId::RESONANT_PULSE)?
        } else {
            CooldownAdjust::None
        };

        let base_absorb = self.ab_int(caster, data, "base_absorb_amount", idx).max(1);
        let buff_dur = self.ab_ticks(caster, data, "buff_duration", idx);
        let radius = self.ab_int(caster, data, "radius", idx);
        let speed = self.ab_int(caster, data, "speed", idx).max(300);

        self.remove_modifiers_where(caster, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == EffectId::RESONANT_PULSE_BARRIER
        });
        self.put_modifier(
            caster,
            Modifier::new(
                ModifierKind::Barrier {
                    effect: EffectId::RESONANT_PULSE_BARRIER,
                    dispel: CoreDispel::Basic,
                    kind: BarrierKind::Physical,
                    remaining: base_absorb,
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::RESONANT_PULSE)),
                Some(buff_dur),
            ),
        );
        self.refresh_stats_of(caster);

        for wave in self
            .void_spirit
            .pulses
            .iter_mut()
            .filter(|wave| wave.caster == caster)
        {
            wave.barrier_open = false;
            wave.returns.clear();
        }
        if self.void_spirit.pulses.len() >= MAX_RESONANT_PULSES {
            self.void_spirit.pulses.remove(0);
        }
        self.void_spirit.pulses.push(ResonantPulseWave {
            caster,
            origin,
            level: idx as u8,
            cur_radius: 0,
            max_radius: radius,
            speed_per_tick: (speed / rules::TICKS_PER_SECOND as i32).max(1),
            hit: Vec::new(),
            barrier_open: true,
            returns: Vec::new(),
        });
        Some(adjust)
    }

    fn astral_step_landing(&self, caster: Entity, start: Vec2, aim: Vec2, idx: usize) -> Vec2 {
        let data = &VOID_SPIRIT_ASTRAL_STEP;
        let min_dist = self.ab_int(caster, data, "min_travel_distance", idx);
        let max_dist = self.reach_of(
            caster,
            self.ab_int(caster, data, "max_travel_distance", idx),
        );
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

    fn apply_astral_step_hit(&mut self, caster: Entity, victim: Entity, idx: usize, amp: i32) {
        let data = &VOID_SPIRIT_ASTRAL_STEP;
        let pop_delay = self
            .ab_ticks(caster, data, "pop_damage_delay", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let pop_dmg = self.ab_int(caster, data, "pop_damage", idx);
        let slow_pct = self.ab_int(caster, data, "movement_slow_pct", idx) as i16;
        let crit_pct = self
            .ab_int(caster, data, "crit_damage", idx)
            .clamp(0, i32::from(u16::MAX)) as u16;
        let potency = self.backstab_potency(caster, victim, self.item_potency(caster));
        let bonus = self.ab_int(caster, data, "bonus_potency", idx) as u16 * 100;
        let potency = bota_core::ItemPotency::from_bp(potency.basis_points().saturating_add(bonus));
        self.perform_instant_attack(InstantAttackSpec {
            roll_damage: true,
            attack_ability: Some(AbilityId::ASTRAL_STEP),
            item_potency: Some(potency),
            min_crit_pct: crit_pct,
            ..InstantAttackSpec::with_procs(caster, victim)
        });
        self.put_modifier(
            victim,
            Modifier::new(
                ModifierKind::AstralStepMark {
                    slow_pct,
                    damage: pop_dmg,
                    damage_amp_bp: amp,
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::ASTRAL_STEP)),
                Some(u32::from(pop_delay)),
            ),
        );
        self.refresh_stats_of(victim);
        let target = AstralMarkTarget { victim, caster };
        if self.has_astral_mark(victim, caster) && !self.void_spirit.astral_marks.contains(&target)
        {
            self.void_spirit.astral_marks.push(target);
        }
    }

    /// R — Astral Step: charge-based instant dash striking all enemies along the path with an
    /// instant attack, Void Mark slow, and delayed Magical detonation.
    pub(crate) fn cast_astral_step(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if !self.alive(caster) || self.rooted(caster) || self.leashed(caster) {
            return None;
        }
        let aim = match target {
            Target::Pos(p) => clamp_to_map(p),
            Target::Unit(id) => self.of_wire(id).and_then(|u| self.pos(u))?,
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => return None,
        };
        let start = self.pos(caster)?;
        let adjust = self.consume_ability_charge(caster, AbilityId::ASTRAL_STEP)?;
        let idx = level.min(2);
        let land = self.astral_step_landing(caster, start, aim, idx);
        if let Some(tr) = self.transform.get_mut(caster) {
            tr.pos = land;
        }

        let radius = self.ab_int(caster, &VOID_SPIRIT_ASTRAL_STEP, "radius", idx);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let victims = self.enemies_in_line(caster, start, land, radius, true);
        for victim in victims {
            self.apply_astral_step_hit(caster, victim, idx, amp);
        }
        Some(adjust)
    }

    pub(super) fn on_spirit_modifier_removed(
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
            && let ModifierKind::AstralStepMark {
                damage,
                damage_amp_bp,
                ..
            } = removed.kind
            && self.alive(unit)
        {
            self.push_spell_hit(
                removed.source,
                AbilityId::ASTRAL_STEP,
                unit,
                damage,
                DamageKind::Magical,
                damage_amp_bp,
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

    pub(super) fn untrack_astral_mark(&mut self, victim: Entity, caster: Entity) {
        if !self.has_astral_mark(victim, caster) {
            self.void_spirit
                .astral_marks
                .retain(|mark| *mark != AstralMarkTarget { victim, caster });
        }
    }

    /// Cleans up Void Spirit runtime state on death, reincarnation, reset, or despawn.
    pub(crate) fn teardown_void_spirit(&mut self, entity: Entity, full: bool) {
        self.void_spirit.dissimilates.retain(|d| d.caster != entity);
        self.void_spirit.pulls.retain(|p| p.victim != entity);
        self.void_spirit
            .astral_marks
            .retain(|mark| mark.victim != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::DISSIMILATE_PHASE
        });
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
            self.remove_modifiers_where(pull.victim, RemovalReason::Teardown, |held| {
                held.kind.effect_id() == EffectId::AETHER_REMNANT_PULL
                    && held.source == Some(entity)
            });
            self.refresh_stats_of(pull.victim);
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
            self.remove_modifiers_where(victim, RemovalReason::Teardown, |held| {
                held.kind.effect_id() == EffectId::ASTRAL_STEP_DEBUFF && held.source == Some(entity)
            });
            self.refresh_stats_of(victim);
        }
    }

    pub(crate) fn tick_void_spirit(&mut self) {
        self.tick_aether_remnants();
        self.tick_aether_pulls();
        self.tick_dissimilates();
        self.tick_resonant_pulses();
        let mut marks = std::mem::take(&mut self.void_spirit.astral_marks);
        marks.retain(|mark| self.has_astral_mark(mark.victim, mark.caster));
        self.void_spirit.astral_marks = marks;
    }

    fn aether_watch_ends(
        &self,
        remnant: AetherRemnant,
        distance: i32,
    ) -> impl Iterator<Item = Vec2> {
        let period = VOID_SPIRIT_AETHER_REMNANT
            .value("rotation_speed")
            .talented(usize::from(remnant.level), |key| {
                key == "special_bonus_shard"
            })
            .secs()
            .ticks();
        let turn = u32::from(remnant.watch_ticks) * 65_536 / period;
        let rotating = Angle {
            brads: remnant
                .gaze
                .brads
                .wrapping_add(32_768)
                .wrapping_add(turn as u16),
        };
        [remnant.gaze, rotating]
            .into_iter()
            .take(if remnant.shard { 2 } else { 1 })
            .map(move |angle| point_ahead(remnant.pos, angle, Fixed::from_int(distance)))
    }

    pub(crate) fn aether_remnant_sights(&self) -> Vec<super::visibility::RemnantSight> {
        let data = &VOID_SPIRIT_AETHER_REMNANT;
        let mut sights = Vec::new();
        for &remnant in &self.void_spirit.remnants {
            let Some(side) = self
                .team
                .get(remnant.owner)
                .copied()
                .filter(|_| remnant.arrived && remnant.ticks_left > 0)
            else {
                continue;
            };
            let level = usize::from(remnant.level);
            let distance = self.ab_aoe(remnant.owner, data, "remnant_watch_distance", level);
            let radius = self.ab_aoe(remnant.owner, data, "watch_path_vision_radius", level);
            let detection = if remnant.shard {
                self.ab_int(remnant.owner, data, "truesight_range", level)
            } else {
                0
            };
            for (lane, end) in self.aether_watch_ends(remnant, distance).enumerate() {
                sights.push((
                    side,
                    remnant.pos,
                    end,
                    radius,
                    if lane == 0 { detection } else { 0 },
                ));
            }
        }
        sights
    }

    fn aether_remnant_in_gaze(&self, r: AetherRemnant, lvl: usize) -> Vec<Entity> {
        let data = &VOID_SPIRIT_AETHER_REMNANT;
        let watch_dist = self.ab_aoe(r.owner, data, "remnant_watch_distance", lvl);
        let watch_rad = self.ab_int(r.owner, data, "remnant_watch_radius", lvl);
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
        amp: i32,
    ) {
        let data = &VOID_SPIRIT_AETHER_REMNANT;
        self.hits.push_back(Hit::spell(
            Some(r.owner),
            Some(Inflictor::Ability(AbilityId::AETHER_REMNANT)),
            victim,
            impact_dmg,
            DamageKind::Magical,
            amp,
        ));
        let Some(start) = self.pos(victim).filter(|_| !self.is_debuff_immune(victim)) else {
            return;
        };
        let pull_ticks = self.ab_ticks(r.owner, data, "pull_duration", lvl);
        let pull_pct = self
            .ab_int(r.owner, data, "pull_destination", lvl)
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
        self.apply_ability_mod(
            victim,
            ModifierKind::StatMod {
                effect: EffectId::AETHER_REMNANT_PULL,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
            },
            Some(r.owner),
            AbilityId::AETHER_REMNANT,
            Some(pull_ticks),
        );
        if self.aether_pull_time(victim, r.owner).is_some() {
            let delta = r.pos - start;
            let dest = start + delta * Fixed::from_ratio(pull_pct, 100);
            self.void_spirit.pulls.push(AetherPull {
                victim,
                caster: r.owner,
                dest,
                safe: start,
            });
        }
        self.refresh_stats_of(victim);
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
    }

    pub(super) fn end_aether_pull(&mut self, victim: Entity, caster: Entity) {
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
                transform.pos = if land.cleared { land.at } else { pull.safe };
            }
        }
    }

    fn aether_remnant_burn_creeps(
        &mut self,
        idx: usize,
        in_gaze: &[Entity],
        impact_dmg: i32,
        amp: i32,
    ) {
        let r = self.void_spirit.remnants[idx];
        let lvl = usize::from(r.level).min(3);
        let data = &VOID_SPIRIT_AETHER_REMNANT;
        let creep_rate = self.ab_ticks(r.owner, data, "damage_tick_rate", lvl).max(1) as u16;
        if r.creep_tick_acc < creep_rate {
            return;
        }
        self.void_spirit.remnants[idx].creep_tick_acc = 0;
        let pct = self.ab_int(r.owner, data, "creep_damage_pct", lvl);
        let creep_dmg = (impact_dmg * pct / 100).max(1);
        for &e in in_gaze {
            if self.kind.get(e) != Some(&UnitKind::Hero) {
                self.hits.push_back(Hit::spell(
                    Some(r.owner),
                    Some(Inflictor::Ability(AbilityId::AETHER_REMNANT)),
                    e,
                    creep_dmg,
                    DamageKind::Magical,
                    amp,
                ));
            }
        }
    }

    fn tick_aether_remnants(&mut self) {
        if self.void_spirit.remnants.is_empty() {
            return;
        }
        let data = &VOID_SPIRIT_AETHER_REMNANT;
        let think_interval = data.value("think_interval").first().secs().ticks().max(1) as u16;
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
            let impact_dmg = self.ab_int(r.owner, data, "impact_damage", lvl);
            let amp = self.outgoing_spell_amp_bp(Some(r.owner), DamageKind::Magical);

            if r.shard {
                self.aether_remnant_burn_creeps(idx, &in_gaze, impact_dmg, amp);
            }
            let trigger_target = in_gaze
                .into_iter()
                .find(|&e| !r.shard || self.kind.get(e) == Some(&UnitKind::Hero));
            if let Some(victim) = trigger_target {
                self.trigger_aether_remnant(r, victim, lvl, impact_dmg, amp);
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
                transform.pos = next;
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
        let data = &VOID_SPIRIT_DISSIMILATE;
        for d in finished {
            self.remove_modifiers_where(d.caster, RemovalReason::Expired, |h| {
                h.kind.effect_id() == EffectId::DISSIMILATE_PHASE
            });
            let chosen = d
                .portals
                .get(usize::from(d.chosen_idx))
                .copied()
                .unwrap_or_else(|| self.pos(d.caster).unwrap_or(Vec2::ZERO));
            let land = self.resolve_landing_for(d.caster, chosen).at;
            if let Some(tr) = self.transform.get_mut(d.caster) {
                tr.pos = land;
            }
            self.refresh_stats_of(d.caster);

            let lvl = usize::from(d.level).min(3);
            let dmg_radius = self.ab_int(d.caster, data, "damage_radius", lvl);
            let dmg = self.ab_int(d.caster, data, "AbilityDamage", lvl);
            let root_ticks = self.ab_ticks(d.caster, data, "root_duration", lvl);
            let amp = self.outgoing_spell_amp_bp(Some(d.caster), DamageKind::Magical);
            let enemies = self.enemies_in_radius(d.caster, land, dmg_radius, true);
            for victim in enemies {
                self.hits.push_back(Hit::spell(
                    Some(d.caster),
                    Some(Inflictor::Ability(AbilityId::DISSIMILATE)),
                    victim,
                    dmg,
                    DamageKind::Magical,
                    amp,
                ));
                if root_ticks > 0 {
                    self.put_modifier(
                        victim,
                        Modifier::new(
                            ModifierKind::StatMod {
                                effect: EffectId::DISSIMILATE_ROOT,
                                dispel: CoreDispel::Basic,
                                stackable: false,
                                delta: StatDelta::ZERO,
                                flags: ModFlags::ROOTED,
                            },
                            Some(d.caster),
                            Some(Inflictor::Ability(AbilityId::DISSIMILATE)),
                            Some(root_ticks),
                        ),
                    );
                    self.refresh_stats_of(victim);
                }
            }
        }
    }

    fn apply_resonant_pulse_hit(
        &mut self,
        caster: Entity,
        victim: Entity,
        dmg: i32,
        amp: i32,
        silence_ticks: u32,
    ) {
        self.hits.push_back(Hit::spell(
            Some(caster),
            Some(Inflictor::Ability(AbilityId::RESONANT_PULSE)),
            victim,
            dmg,
            DamageKind::Magical,
            amp,
        ));
        if silence_ticks > 0 {
            self.put_modifier(
                victim,
                Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::RESONANT_PULSE_SILENCE,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::SILENCED,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::RESONANT_PULSE)),
                    Some(silence_ticks),
                ),
            );
            self.refresh_stats_of(victim);
        }
    }

    fn add_resonant_pulse_barrier(&mut self, caster: Entity, bonus: i32) {
        if bonus <= 0 {
            return;
        }
        if let Some(mods) = self.modifiers.get_mut(caster) {
            for h in &mut mods.0 {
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
        let mut pulses = std::mem::take(&mut self.void_spirit.pulses);
        pulses.retain_mut(|wave| {
            let Some(caster_pos) = self.pos(wave.caster).filter(|_| self.alive(wave.caster)) else {
                return false;
            };
            self.advance_pulse_returns(wave, caster_pos);
            if wave.cur_radius < wave.max_radius {
                self.advance_pulse_wave(wave);
            }
            wave.cur_radius < wave.max_radius || !wave.returns.is_empty()
        });
        self.void_spirit.pulses = pulses;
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
        let data = &VOID_SPIRIT_RESONANT_PULSE;
        let lvl = usize::from(wave.level);
        let speed = per_tick(Fixed::from_int(self.ab_int(
            wave.caster,
            data,
            "return_projectile_speed",
            lvl,
        )));
        let mut arrivals = 0;
        wave.returns.retain_mut(|pos| {
            *pos = move_towards(*pos, caster_pos, speed);
            arrivals += i32::from(*pos == caster_pos);
            *pos != caster_pos
        });
        if wave.barrier_open && arrivals > 0 {
            let per_hero = self.ab_int(wave.caster, data, "absorb_per_hero_hit", lvl);
            self.add_resonant_pulse_barrier(wave.caster, arrivals * per_hero);
        }
    }

    fn advance_pulse_wave(&mut self, wave: &mut ResonantPulseWave) {
        let caster = wave.caster;
        let lvl = usize::from(wave.level);
        let data = &VOID_SPIRIT_RESONANT_PULSE;
        let previous = wave.cur_radius;
        wave.cur_radius = (previous + wave.speed_per_tick).min(wave.max_radius);
        let dmg = self.ab_int(caster, data, "damage", lvl);
        let silence = self.ab_ticks(caster, data, "silence_duration_scepter", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        for victim in self.enemies_in_radius(caster, wave.origin, wave.cur_radius, true) {
            if wave.hit.contains(&victim) {
                continue;
            }
            wave.hit.push(victim);
            self.apply_resonant_pulse_hit(caster, victim, dmg, amp, silence);
            if wave.barrier_open
                && self.is_real_hero(victim)
                && let Some(pos) = self.pos(victim)
            {
                wave.returns.push(pos);
            }
        }
    }
}
