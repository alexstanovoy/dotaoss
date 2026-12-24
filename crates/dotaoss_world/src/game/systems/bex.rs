//! Bex & Bogg (`npc_dota_hero_bex`) — Dota 7.42a build 7029:
//! - Innate: Mouth of Madness (`bex_madness`, breakable, strong-dispellable Madness buildup & Mad state)
//! - Q: Cosmic Horrors (`bex_cosmic_horrors`, Shard split into Lesser Cosmic Horrors)
//! - W: Eldritch Grasp (`bex_eldritch_grasp`, ally-anchored latch, slow, reveal, DoT & pull)
//! - E: Shriek of Shuggoth (`bex_shriek` + `bex_shriek_stop`, cone waves or radial waves in Howling Mass)
//! - R: The Howling Mass (`bex_howling_mass`, barrier, Newtonian rolling, chew aura, Shard retaliation)
//!      + Engorge (`bex_engorge`, swallow enemies, pause Madness, extend Mass, disgorge knockback)
//! - D (Scepter): Tendril from Beyond (`bex_tendril` + `bex_tendril_strike`, pip ward slamming highest-Madness line)

use dotaoss_core::heroes::bex::data::{
    BEX_COSMIC_HORRORS_V as HORRORS, BEX_ELDRITCH_GRASP_V as GRASP, BEX_ENGORGE_V as ENGORGE,
    BEX_HOWLING_MASS_V as MASS, BEX_MADNESS_V as MADNESS, BEX_SHRIEK, BEX_SHRIEK_V as SHRIEK,
    BEX_TENDRIL_STRIKE, BEX_TENDRIL_STRIKE_V as TENDRIL_STRIKE, BEX_TENDRIL_V as TENDRIL,
};
use dotaoss_core::heroes::bex::{
    BEX_COSMIC_HORROR_LESSER_UNIT, BEX_COSMIC_HORROR_UNIT, BEX_TENDRIL_UNIT, SELF_STRIKE_TICKS,
};
use dotaoss_core::{
    Control, Damage, Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, Ms, StatDelta,
    clamp_to_map, facing_towards, isqrt64, move_towards, point_ahead, rules, turn_towards,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, RejectReason,
    RelocationCause, Target, Team, UnitKind, Vec2,
};

use super::cadence::{beats, period_of_ms};
use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{
    Hit, Landed, Modifier, ModifierExtra, PushKind, RemovalReason, StatBonus, Stats, UnitOrder,
    World, wire_id,
};

const MAX_MADNESS: usize = 64;
const MAX_PENDING: usize = 160;
const MAX_HORRORS: usize = 128;
const MAX_GRASPS: usize = 32;
const MAX_GRASP_PULLS: usize = 64;
const MAX_SHRIEKS: usize = 16;
const MAX_SHRIEK_WAVES: usize = 128;
const MAX_HOWLING_MASSES: usize = 16;
const MAX_ENGORGES: usize = 16;
const MAX_TENDRILS: usize = 16;
const MAX_WAVE_HITS: usize = 64;
const MAX_GRASP_VICTIMS: usize = 32;
const MAX_ENGORGE_VICTIMS: usize = 32;
const TPS: i64 = rules::TICKS_PER_SECOND as i64;

fn deg_angle(deg: i32) -> Angle {
    Angle {
        brads: ((i64::from(deg) * 65_536 / 360) & 0xFFFF) as u16,
    }
}

fn push_capped<T>(list: &mut Vec<T>, cap: usize, item: T) {
    if list.len() >= cap {
        list.remove(0);
    }
    list.push(item);
}

fn take_where<T>(list: &mut Vec<T>, pred: impl Fn(&T) -> bool) -> Vec<T> {
    let (out, keep): (Vec<_>, Vec<_>) = list.drain(..).partition(pred);
    *list = keep;
    out
}

fn integrate_mass_velocity(
    (vx0, vy0): (i32, i32),
    drive: Option<(i64, i64, i64, i64)>,
    mass: i64,
    cd: i64,
    pow: i32,
    max_v: i64,
) -> (i32, i32) {
    let (mut vx, mut vy) = (i64::from(vx0), i64::from(vy0));
    let (mut dvx, mut dvy) = (0i64, 0i64);
    let spd0 = isqrt64(vx * vx + vy * vy);
    if spd0 > 0 && cd > 0 {
        let drag = if pow <= 1000 {
            cd * spd0 / 1000
        } else {
            cd * (spd0 / 1000) * spd0 / 1000
        };
        let decel = (drag * 1000 / (TPS * mass)).min(spd0);
        dvx -= vx * decel / spd0;
        dvy -= vy * decel / spd0;
    }
    if let Some((dx, dy, d, total_force)) = drive {
        let accel = total_force * 1_000_000 / (TPS * mass);
        dvx += accel * dx / d;
        dvy += accel * dy / d;
    }
    vx += dvx;
    vy += dvy;
    let spd = isqrt64(vx * vx + vy * vy);
    if spd > max_v && spd > 0 {
        (vx, vy) = (vx * max_v / spd, vy * max_v / spd);
    }
    (vx as i32, vy as i32)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct SlotSwap {
    pub swapped: bool,
    pub cd_end: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MadnessRecord {
    pub victim: Entity,
    pub caster: Entity,
    pub stacks_milli: i32,
    pub decay_delay_ticks: u16,
    pub decay_acc_scaled: u32,
    pub mad_attack_cd: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub enum BexPendingKind {
    #[state_hash(tag = 0)]
    HorrorGlob {
        lvl: usize,
        from: Vec2,
        to: Vec2,
        elapsed: u16,
        total: u16,
        vision: i32,
    },
    #[state_hash(tag = 1)]
    Horror {
        lvl: usize,
        lesser: bool,
        preferred: Option<Entity>,
        dest: Vec2,
        lifetime: u16,
    },
    #[state_hash(tag = 2)]
    Tendril { dest: Vec2 },
    /// A strike a mad unit aimed at itself, on its way out and back.
    #[state_hash(tag = 3)]
    SelfStrike { victim: Entity },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BexPending {
    pub caster: Entity,
    pub ticks_left: u16,
    pub kind: BexPendingKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CosmicHorrorUnit {
    pub unit: Entity,
    pub caster: Entity,
    pub lvl: usize,
    pub lesser: bool,
    pub preferred: Option<Entity>,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EldritchGraspState {
    pub caster: Entity,
    pub ally: Entity,
    pub lvl: usize,
    pub elapsed: u16,
    pub total: u16,
    pub think_acc: u16,
    pub ticks_fired: u8,
    pub victims: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EldritchGraspPull {
    pub caster: Entity,
    pub ally: Entity,
    pub victim: Entity,
    pub lvl: usize,
    pub ticks_left: u16,
    pub last_ally_pos: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BexShriekState {
    pub caster: Entity,
    pub lvl: usize,
    pub radial: bool,
    pub facing: Angle,
    pub desired_facing: Angle,
    pub elapsed: u16,
    pub total: u16,
    pub waves_fired: u8,
    pub swap: SlotSwap,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BexShriekWave {
    pub caster: Entity,
    pub origin: Vec2,
    pub facing: Angle,
    pub dist_traveled: i32,
    pub max_dist: i32,
    pub speed: i32,
    pub start_w: i32,
    pub end_w: i32,
    pub vision: i32,
    pub damage: i32,
    pub madness_milli: i32,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HowlingMassState {
    pub caster: Entity,
    pub lvl: usize,
    pub transform_ticks: u16,
    pub ticks_left: u16,
    pub chewing_ticks: u16,
    pub barrier_remaining: Fixed,
    pub shard_damage_acc: Fixed,
    pub shard_releases: u16,
    pub shard_release_cd: u16,
    pub vel_x_milli: i32,
    pub vel_y_milli: i32,
    pub move_goal: Option<Vec2>,
    pub drive_age: u16,
    pub drive_facing: Angle,
    pub last_pos: Vec2,
    pub swap: SlotSwap,
}

impl HowlingMassState {
    pub(super) fn is_barrier(ef: Ef) -> bool {
        ef == Ef::BEX_HOWLING_MASS
    }

    /// Soaks damage from Bex's Howling Mass barrier without ending `BEX_HOWLING_MASS` on break.
    pub(super) fn absorb(masses: &mut [Self], target: Entity, damage: Damage) -> Damage {
        let Some(m) = masses
            .iter_mut()
            .find(|m| m.caster == target && m.barrier_remaining > Fixed::ZERO)
        else {
            return Damage::ZERO;
        };
        let soaked = damage.min(Damage::fixed(m.barrier_remaining));
        let lost = soaked.health().raw;
        m.barrier_remaining.raw = m.barrier_remaining.raw.saturating_sub(lost).max(0);
        m.shard_damage_acc.raw = m.shard_damage_acc.raw.saturating_add(lost);
        soaked
    }
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EngorgeState {
    pub caster: Entity,
    pub lvl: usize,
    pub ticks_left: u16,
    pub victims: Vec<Entity>,
    pub move_dir: Angle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TendrilUnit {
    pub unit: Entity,
    pub caster: Entity,
    pub cd_ticks: u16,
    pub windup_ticks: u16,
    pub windup_aim: Option<Vec2>,
}

/// Match-scoped Bex & Bogg runtime state. Emits zero bytes to `StateHash` when idle.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x5E)]
pub struct BexState {
    pub madness: Vec<MadnessRecord>,
    pub pending: Vec<BexPending>,
    pub horrors: Vec<CosmicHorrorUnit>,
    pub grasps: Vec<EldritchGraspState>,
    pub grasp_pulls: Vec<EldritchGraspPull>,
    pub shrieks: Vec<BexShriekState>,
    pub shriek_waves: Vec<BexShriekWave>,
    pub howling_masses: Vec<HowlingMassState>,
    pub engorges: Vec<EngorgeState>,
    pub tendrils: Vec<TendrilUnit>,
}

impl BexState {
    pub fn is_idle(&self) -> bool {
        self.madness.is_empty()
            && self.pending.is_empty()
            && self.horrors.is_empty()
            && self.grasps.is_empty()
            && self.grasp_pulls.is_empty()
            && self.shrieks.is_empty()
            && self.shriek_waves.is_empty()
            && self.howling_masses.is_empty()
            && self.engorges.is_empty()
            && self.tendrils.is_empty()
    }
}

impl World {
    // -------------------------------------------------------------------------
    // Queries & compact helpers
    // -------------------------------------------------------------------------

    pub(crate) fn bex_owns_movement(&self, u: Entity) -> bool {
        self.bex.shrieks.iter().any(|s| s.caster == u && !s.radial)
            || self.is_bex_howling_mass(u)
            || self.bex.grasp_pulls.iter().any(|p| p.victim == u)
            || (self.has_effect(u, Ef::BEX_MADNESS_DEBUFF) && !self.is_debuff_immune(u))
    }

    pub(crate) fn bex_allows_cast_facing(&self, u: Entity) -> bool {
        self.is_bex_howling_mass(u)
            && !self.bex.shrieks.iter().any(|s| s.caster == u && !s.radial)
            && !self.has_effect(u, Ef::BEX_MADNESS_DEBUFF)
    }

    fn aim_dir(&self, u: Entity, from: Vec2, to: Vec2) -> Angle {
        if to == from {
            self.transform.get(u).map_or(Angle::default(), |t| t.facing)
        } else {
            facing_towards(from, to)
        }
    }

    fn target_pos(&self, target: Target) -> Option<Vec2> {
        match target {
            Target::Pos(p) => Some(p),
            Target::Unit(id) => self.of_wire(id).and_then(|u| self.pos(u)),
            Target::Vector { start, .. } | Target::VectorUnit { end: start, .. } => Some(start),
            Target::None => None,
        }
    }

    pub(crate) fn is_bex_shrieking(&self, c: Entity) -> bool {
        self.bex.shrieks.iter().any(|s| s.caster == c)
    }

    pub(crate) fn is_bex_howling_mass(&self, c: Entity) -> bool {
        self.bex.howling_masses.iter().any(|m| m.caster == c)
    }

    pub(crate) fn is_bex_engorging(&self, c: Entity) -> bool {
        self.bex.engorges.iter().any(|e| e.caster == c)
    }

    pub(crate) fn bex_horror_building_damage_pct(&self, attacker: Entity) -> i32 {
        let c = self
            .bex
            .horrors
            .iter()
            .find(|h| h.unit == attacker)
            .map_or(attacker, |h| h.caster);
        self.lv_int(c, &HORRORS.building_damage_multiplier, 0)
    }

    pub(crate) fn bex_madness_stacks(&self, u: Entity) -> i32 {
        self.bex
            .madness
            .iter()
            .find(|m| m.victim == u)
            .map_or(0, |m| m.stacks_milli / 1000)
    }

    pub(crate) fn bex_effective_targeting(
        &self,
        c: Entity,
        resolved: dotaoss_core::AbilityDef,
    ) -> dotaoss_core::AbilityDef {
        if resolved.id == Ab::BEX_SHRIEK && self.has_effect(c, Ef::BEX_HOWLING_MASS) {
            return dotaoss_core::AbilityDef {
                aim: dotaoss_proto::Aim::Own,
                ..resolved
            };
        }
        resolved
    }

    pub(crate) fn bex_refusal(&self, u: Entity, ab: Ab) -> Option<RejectReason> {
        let bad = (ab == Ab::BEX_SHRIEK_STOP && !self.is_bex_shrieking(u))
            || (ab == Ab::BEX_ENGORGE && !self.is_bex_howling_mass(u))
            || (ab == Ab::BEX_TENDRIL && !self.has_scepter(u));
        bad.then_some(RejectReason::NotCastable)
    }

    fn clear_ef(&mut self, u: Entity, ef: Ef) {
        self.remove_modifiers_where(u, RemovalReason::Expired, |m| m.kind.effect_id() == ef);
    }

    fn put_tag(&mut self, on: Entity, by: Entity, ab: Ab, ef: Ef, dur: Option<u32>) {
        self.apply_ability_stat_mod(
            on,
            Mk::stat_mod(ef, StatDelta::ZERO, ModFlags::NONE),
            Some(by),
            ab,
            dur,
        );
    }

    fn put_laid(&mut self, on: Entity, by: Entity, ab: Ab, ef: Ef, lvl: usize, dur: Option<u32>) {
        let delta = self.laid_stat(ef, by, lvl).delta;
        self.apply_ability_stat_mod(
            on,
            Mk::stat_mod(ef, delta, ModFlags::NONE),
            Some(by),
            ab,
            dur,
        );
    }

    fn put_resisted(
        &mut self,
        on: Entity,
        by: Entity,
        ab: Ab,
        kind: impl Into<dotaoss_core::DeltaModifier>,
        base: u32,
    ) -> u32 {
        let dm = kind.into();
        let dur = self.resisted_ticks_on(on, Some(by), dm.kind, base);
        self.apply_ability_stat_mod(on, dm, Some(by), ab, Some(dur));
        dur
    }

    fn spawn_bex_summon(
        &mut self,
        c: Entity,
        ab: Ab,
        def: &'static dotaoss_core::UnitDef,
        dest: Vec2,
        dur: u32,
        cap: usize,
    ) -> Entity {
        let side = self.team.get(c).copied().unwrap_or(Team::Radiant);
        let spot = self
            .resolve_landing_as(crate::game::LandingBody::of_def(def, side), dest)
            .at;
        self.spawn_timed_summon(c, ab, def, spot, dur.max(1), None, cap)
    }

    fn magic_hit(&mut self, c: Entity, ab: Ab, v: Entity, dmg: i32) {
        if dmg > 0 {
            self.push_spell_hit(Some(c), ab, v, dmg, Dk::Magical);
        }
    }

    fn enemies_in(&self, side: Team, at: Vec2, r: Fixed, pierces: bool) -> Vec<Entity> {
        self.entities
            .iter()
            .filter(|&u| {
                self.valid_spell_hit_enemy(side, u, pierces)
                    && self.pos(u).is_some_and(|p| p.within(at, r))
            })
            .collect()
    }

    fn ensure_swap(&mut self, c: Entity, from: Ab, to: Ab, s: &mut SlotSwap) {
        if !s.swapped {
            s.cd_end = self.swap_ability_slot_in(c, from, to);
            s.swapped = true;
        }
    }

    fn restore_swap(&mut self, c: Entity, from: Ab, to: Ab, s: SlotSwap) {
        if s.swapped {
            self.swap_ability_slot_out(c, from, to, s.cd_end);
        }
    }

    // -------------------------------------------------------------------------
    // Innate — Mouth of Madness (`bex_madness`)
    // -------------------------------------------------------------------------

    pub(crate) fn apply_bex_madness(
        &mut self,
        c: Entity,
        v: Entity,
        amt_milli: i32,
        from_mad: bool,
    ) {
        if amt_milli <= 0
            || !self.alive(v)
            || self.kind.get(v) != Some(&UnitKind::Hero)
            || self.is_debuff_immune(v)
            || self.has_ability_or_innate(v, Ab::BEX_MADNESS)
            || (!from_mad && (!self.passive_active(c, Ab::BEX_MADNESS) || self.wears_illusion(c)))
        {
            return;
        }
        let max_s = self.lv_int(c, &MADNESS.max_madness, 0).max(1);
        let max_m = max_s * 1000;
        let delay = self.lv_ticks(c, &MADNESS.madness_recovery_delay, 0).max(1) as u16;
        let was_mad = self.has_effect(v, Ef::BEX_MADNESS_DEBUFF);

        let (now, triggered) = if let Some(r) = self.bex.madness.iter_mut().find(|r| r.victim == v)
        {
            r.caster = c;
            r.decay_delay_ticks = delay;
            r.decay_acc_scaled = 0;
            let prev = r.stacks_milli;
            r.stacks_milli = (r.stacks_milli + amt_milli).min(max_m);
            (
                r.stacks_milli,
                !was_mad && prev < max_m && r.stacks_milli >= max_m,
            )
        } else {
            let capped = amt_milli.min(max_m);
            push_capped(
                &mut self.bex.madness,
                MAX_MADNESS,
                MadnessRecord {
                    victim: v,
                    caster: c,
                    stacks_milli: capped,
                    decay_delay_ticks: delay,
                    decay_acc_scaled: 0,
                    mad_attack_cd: 0,
                },
            );
            (capped, !was_mad && capped >= max_m)
        };
        let display = (now / 1000).clamp(1, max_s) as u16;
        self.sync_madness_tracker(c, v, display, u32::from(delay) + 15);
        if triggered {
            self.trigger_madness_debuff(c, v);
        }
    }

    fn sync_madness_tracker(&mut self, c: Entity, v: Entity, stacks: u16, dur: u32) {
        let mr_bp = {
            let values = self.caster_values(c);
            Self::effect_stat(
                Ef::BEX_MADNESS_TRACKER,
                &Laying::new(0, &values).with_stacks(stacks),
            )
            .magic_resist_bp
        };
        let kind = Mk::stacks_mod(
            Ef::BEX_MADNESS_TRACKER,
            CoreDispel::Strong,
            stacks,
            100,
            StatDelta::ZERO,
        );
        let held = Modifier::from_delta(
            kind,
            Some(c),
            Some(Inflictor::Ability(Ab::BEX_MADNESS)),
            Some(dur.max(1)),
        )
        .with_extra(ModifierExtra {
            magic_resist_bp: mr_bp.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
            ..Default::default()
        });
        self.remove_modifiers_where(v, RemovalReason::Replaced, |m| {
            m.kind.effect_id() == Ef::BEX_MADNESS_TRACKER
        });
        self.put_modifier(v, held);
    }

    fn trigger_madness_debuff(&mut self, c: Entity, v: Entity) {
        let base = self.lv_ticks(c, &MADNESS.debuff_duration, 0).max(1);
        let kind = Mk::stat_mod(
            Ef::BEX_MADNESS_DEBUFF,
            self.laid_stat(Ef::BEX_MADNESS_DEBUFF, c, 0).delta,
            ModFlags::NONE,
        );
        self.cancel_action(v);
        if let Some(o) = self.orders.get_mut(v) {
            (o.current, o.pending) = (UnitOrder::Stand, None);
        }
        self.put_resisted(v, c, Ab::BEX_MADNESS, kind, base);
        self.ensure_stats(v);
        if let Some(r) = self.bex.madness.iter_mut().find(|r| r.victim == v) {
            r.mad_attack_cd = self
                .stats
                .get(v)
                .map_or(4, |s| (Self::mad_interval(s) / 3).max(2));
        }
    }

    pub(crate) fn on_attack_landed_bex(&mut self, by: Entity, on: Entity) {
        if !self.alive(by) || !self.alive(on) || !self.foes(by, on) {
            return;
        }
        if self.has_ability_or_innate(by, Ab::BEX_MADNESS) && !self.wears_illusion(by) {
            let mad = self.lv_int(by, &MADNESS.madness_on_hit, 0);
            self.apply_bex_madness(by, on, mad * 1000, false);
        }
        if let Some(h) = self.bex.horrors.iter().find(|h| h.unit == by).copied() {
            let f = if h.lesser {
                &HORRORS.horror_lesser_madness_on_hit
            } else {
                &HORRORS.madness_on_hit
            };
            let mad = self.lv_int(h.caster, f, h.lvl);
            self.apply_bex_madness(h.caster, on, mad * 1000, false);
        }
    }

    #[inline(never)]
    pub(crate) fn on_damage_bex(&mut self, felt: &[Landed]) {
        if !self.drafted_kits.enabled {
            return;
        }
        for blow in felt {
            let Some(c) = blow.source else { continue };
            if !blow.spell
                || blow.amount <= 0
                || blow.removal
                || blow.reflected
                || !self.has_ability_or_innate(c, Ab::BEX_MADNESS)
                || !self.foes(c, blow.target)
            {
                continue;
            }
            let own = matches!(
                blow.inflictor,
                Some(Inflictor::Ability(
                    Ab::BEX_COSMIC_HORRORS
                        | Ab::BEX_ELDRITCH_GRASP
                        | Ab::BEX_SHRIEK
                        | Ab::BEX_HOWLING_MASS
                        | Ab::BEX_ENGORGE
                        | Ab::BEX_MADNESS
                        | Ab::BEX_TENDRIL
                        | Ab::BEX_TENDRIL_STRIKE
                ))
            );
            if !own {
                let mad = self.lv_int(c, &MADNESS.ability_draft_spell_damage_madness, 0);
                self.apply_bex_madness(c, blow.target, mad * 1000, false);
            }
        }
    }

    // -------------------------------------------------------------------------
    // Q — Cosmic Horrors (`bex_cosmic_horrors`)
    // -------------------------------------------------------------------------

    pub(crate) fn cast_bex_cosmic_horrors(
        &mut self,
        c: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some((from, raw_to, _)) =
            self.validate_point_cast(c, Ab::BEX_COSMIC_HORRORS, target, None)
        else {
            return false;
        };
        let min_r = self.lv_int(c, &HORRORS.min_range, lvl);
        let to = if from.within(raw_to, rules::units(min_r)) {
            clamp_to_map(point_ahead(
                from,
                self.aim_dir(c, from, raw_to),
                rules::units(min_r),
            ))
        } else {
            raw_to
        };
        let total = self
            .lv_ticks(c, &HORRORS.projectile_travel_time, lvl)
            .max(1) as u16;
        let vision = self.lv_int(c, &HORRORS.projectile_vision, lvl);
        push_capped(
            &mut self.bex.pending,
            MAX_PENDING,
            BexPending {
                caster: c,
                ticks_left: total,
                kind: BexPendingKind::HorrorGlob {
                    lvl,
                    from,
                    to,
                    elapsed: 0,
                    total,
                    vision,
                },
            },
        );
        true
    }

    fn detonate_horror_glob(&mut self, c: Entity, lvl: usize, from: Vec2, to: Vec2) {
        let Some(side) = self.team.get(c).copied() else {
            return;
        };
        let r = self.ability_reach(
            c,
            Ab::BEX_COSMIC_HORRORS,
            self.lv_int(c, &HORRORS.impact_radius, lvl),
        );
        let (dmg, mad) = (
            self.lv_int(c, &HORRORS.impact_damage, lvl),
            self.lv_int(c, &HORRORS.impact_madness, lvl),
        );
        let root_base = self.lv_ticks(c, &HORRORS.root_duration, lvl).max(1);
        let per = self.lv_int(c, &HORRORS.horrors_per_hero, lvl).max(1);
        let over = self.lv_int(c, &HORRORS.horror_overshoot_range, lvl);
        let life = self.lv_ticks(c, &HORRORS.horror_lifetime, lvl).max(1) as u16;
        let dir = if to == from {
            Angle::default()
        } else {
            facing_towards(from, to)
        };

        for v in self.enemies_in(side, to, r, true) {
            self.magic_hit(c, Ab::BEX_COSMIC_HORRORS, v, dmg);
            self.apply_bex_madness(c, v, mad * 1000, false);
            self.put_resisted(
                v,
                c,
                Ab::BEX_COSMIC_HORRORS,
                Mk::stat_mod(
                    Ef::BEX_COSMIC_HORRORS_ROOTED,
                    StatDelta::ZERO,
                    ModFlags::NONE,
                ),
                root_base,
            );
            let vpos = self.pos(v).unwrap_or(to);
            for ord in 0..per {
                let dest = clamp_to_map(point_ahead(vpos, dir, rules::units(over)));
                self.queue_horror(c, lvl, false, Some(v), dest, life, ord as u16);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn queue_horror(
        &mut self,
        c: Entity,
        lvl: usize,
        lesser: bool,
        pref: Option<Entity>,
        dest: Vec2,
        lifetime: u16,
        ord: u16,
    ) {
        let min_t = self
            .lv_ticks(c, &HORRORS.secondary_projectile_time_min, lvl)
            .max(1);
        let max_t = self
            .lv_ticks(c, &HORRORS.secondary_projectile_time_max, lvl)
            .max(min_t);
        let delay = if max_t == min_t {
            min_t
        } else {
            self.rng
                .for_spell_choice(wire_id(c), self.tick, ord)
                .below(max_t - min_t + 1)
                + min_t
        } as u16;
        push_capped(
            &mut self.bex.pending,
            MAX_PENDING,
            BexPending {
                caster: c,
                ticks_left: delay,
                kind: BexPendingKind::Horror {
                    lvl,
                    lesser,
                    preferred: pref,
                    dest,
                    lifetime,
                },
            },
        );
    }

    fn spawn_horror(
        &mut self,
        c: Entity,
        l: usize,
        lesser: bool,
        pref: Option<Entity>,
        dest: Vec2,
        life: u16,
    ) {
        if !self.entities.contains(c) {
            return;
        }
        let def = if lesser {
            &BEX_COSMIC_HORROR_LESSER_UNIT
        } else {
            &BEX_COSMIC_HORROR_UNIT
        };
        let mut hp = self.lv_int(c, &HORRORS.horror_health, l).max(1);
        let mut dmg = self.lv_int(c, &HORRORS.horror_damage_min, l);
        let ms = self.lv_int(c, &HORRORS.horror_speed, l);
        if lesser {
            let hp_pct = self
                .lv_int(c, &HORRORS.horror_lesser_health_percent, l)
                .max(1);
            let dmg_pct = self
                .lv_int(c, &HORRORS.horror_lesser_damage_percent, l)
                .max(1);
            let _bp = self.lv_int(c, &HORRORS.horror_lesser_bounty_percent, l);
            hp = (hp * hp_pct / 100).max(1);
            dmg = (dmg * dmg_pct / 100).max(1);
        }
        let u = self.spawn_bex_summon(
            c,
            Ab::BEX_COSMIC_HORRORS,
            def,
            dest,
            u32::from(life),
            MAX_HORRORS,
        );
        self.stat_bonus.insert(
            u,
            StatBonus {
                max_hp: hp - def.max_hp,
                damage: dmg - def.damage,
                move_speed: Some(ms),
                armor: 0,
            },
        );
        self.put_laid(
            u,
            c,
            Ab::BEX_COSMIC_HORRORS,
            Ef::BEX_COSMIC_HORROR_BEHAVIOR,
            l,
            None,
        );
        push_capped(
            &mut self.bex.horrors,
            MAX_HORRORS,
            CosmicHorrorUnit {
                unit: u,
                caster: c,
                lvl: l,
                lesser,
                preferred: pref,
            },
        );
        self.ensure_stats(u);
        self.fill_pools(u);
    }

    #[inline(never)]
    pub(crate) fn on_death_bex(&mut self, fallen: Entity) {
        let Some(h) = self
            .bex
            .horrors
            .iter()
            .find(|h| h.unit == fallen && !h.lesser)
            .copied()
        else {
            return;
        };
        let split = self.lv_int(h.caster, &HORRORS.horror_split_on_death, h.lvl);
        if split <= 0 {
            return;
        }
        let rem = self
            .timed_life(fallen)
            .and_then(|m| m.ticks_left.get())
            .unwrap_or(1)
            .max(1) as u16;
        let origin = self.pos(fallen).unwrap_or(Vec2::ZERO);
        let min_r = self.lv_int(h.caster, &HORRORS.horror_split_range_min, h.lvl);
        let max_r = self
            .lv_int(h.caster, &HORRORS.horror_split_range_max, h.lvl)
            .max(min_r);
        let mut rng = self.rng.for_spell_choice(wire_id(fallen), self.tick, 0);
        for i in 0..(split * 2).min(4) {
            let dist = min_r + rng.below((max_r - min_r + 1).max(1) as u32) as i32;
            let dest = clamp_to_map(point_ahead(
                origin,
                deg_angle((i * 180 + rng.below(90) as i32) % 360),
                rules::units(dist),
            ));
            self.queue_horror(h.caster, h.lvl, true, h.preferred, dest, rem, 16 + i as u16);
        }
    }

    // -------------------------------------------------------------------------
    // W — Eldritch Grasp (`bex_eldritch_grasp`)
    // -------------------------------------------------------------------------

    pub(crate) fn cast_bex_eldritch_grasp(
        &mut self,
        c: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(ally) = self
            .of_wire(id)
            .filter(|&u| self.alive(u) && !self.foes(c, u))
        else {
            return false;
        };
        let (Some(pos), Some(side)) = (self.pos(ally), self.team.get(c).copied()) else {
            return false;
        };
        if !self.alive(c) {
            return false;
        }

        let total = self.lv_ticks(c, &GRASP.duration, lvl).max(1) as u16;
        let range = self.ability_reach(
            c,
            Ab::BEX_ELDRITCH_GRASP,
            self.lv_int(c, &GRASP.tentacle_range, lvl),
        );
        let mut victims = self.enemies_in(side, pos, range, false);
        victims.truncate(MAX_GRASP_VICTIMS);
        if victims.is_empty() {
            return true;
        }
        self.put_tag(
            ally,
            c,
            Ab::BEX_ELDRITCH_GRASP,
            Ef::BEX_ELDRITCH_GRASP,
            Some(u32::from(total)),
        );
        for &v in &victims {
            self.put_laid(
                v,
                c,
                Ab::BEX_ELDRITCH_GRASP,
                Ef::BEX_ELDRITCH_GRASP_LATCH,
                lvl,
                Some(u32::from(total) + 6),
            );
        }
        self.bex.grasps.retain(|g| g.ally != ally);
        victims.sort_unstable();
        push_capped(
            &mut self.bex.grasps,
            MAX_GRASPS,
            EldritchGraspState {
                caster: c,
                ally,
                lvl,
                elapsed: 0,
                total,
                think_acc: 0,
                ticks_fired: 0,
                victims,
            },
        );
        true
    }

    // -------------------------------------------------------------------------
    // E — Shriek (`bex_shriek` & `bex_shriek_stop`)
    // -------------------------------------------------------------------------

    pub(crate) fn cast_bex_shriek(&mut self, c: Entity, lvl: usize, target: Target) -> bool {
        let Some(from) = self.pos(c).filter(|_| self.alive(c)) else {
            return false;
        };
        let radial = self.is_bex_howling_mass(c);
        let facing = if radial {
            self.aim_dir(c, from, from)
        } else {
            self.aim_dir(c, from, self.target_pos(target).unwrap_or(from))
        };
        if let Some(t) = self.transform.get_mut(c) {
            t.facing = facing;
        }
        self.end_bex_shriek(c);
        let total = self.lv_ticks(c, &SHRIEK.ability_duration, lvl).max(1) as u16;
        let ef = if radial {
            Ef::BEX_SHRIEK_RADIAL
        } else {
            Ef::BEX_SHRIEK
        };
        self.put_tag(c, c, Ab::BEX_SHRIEK, ef, Some(u32::from(total)));
        push_capped(
            &mut self.bex.shrieks,
            MAX_SHRIEKS,
            BexShriekState {
                caster: c,
                lvl,
                radial,
                facing,
                desired_facing: facing,
                elapsed: 0,
                total,
                waves_fired: 0,
                swap: SlotSwap::default(),
            },
        );
        true
    }

    pub(crate) fn cast_bex_shriek_stop(&mut self, c: Entity) -> bool {
        if !self.is_bex_shrieking(c) {
            return false;
        }
        self.clear_ef(c, Ef::BEX_SHRIEK);
        self.clear_ef(c, Ef::BEX_SHRIEK_RADIAL);
        true
    }

    pub(crate) fn end_bex_shriek(&mut self, c: Entity) {
        for s in take_where(&mut self.bex.shrieks, |s| s.caster == c) {
            self.finish_shriek(s);
        }
    }

    // -------------------------------------------------------------------------
    // R — The Howling Mass (`bex_howling_mass`) & Engorge (`bex_engorge`)
    // -------------------------------------------------------------------------

    pub(crate) fn cast_bex_howling_mass(&mut self, c: Entity, lvl: usize) -> bool {
        let Some(pos) = self.pos(c).filter(|_| self.alive(c)) else {
            return false;
        };
        if self.is_bex_howling_mass(c) {
            self.end_bex_howling_mass(c);
        }
        let xf = self.lv_ticks(c, &MASS.transform_duration, lvl).max(1) as u16;
        let total = (self.lv_ticks(c, &MASS.duration, lvl).max(1) as u16).saturating_add(xf);
        let shield = self.lv_int(c, &MASS.shield_base, lvl);
        let stat = self.laid_stat(Ef::BEX_HOWLING_MASS, c, lvl);

        self.put_tag(
            c,
            c,
            Ab::BEX_HOWLING_MASS,
            Ef::BEX_HOWLING_MASS_TRANSFORM,
            Some(u32::from(xf)),
        );
        let m_mod = Modifier::from_delta(
            Mk::stat_mod(Ef::BEX_HOWLING_MASS, stat.delta, ModFlags::NONE),
            Some(c),
            Some(Inflictor::Ability(Ab::BEX_HOWLING_MASS)),
            Some(u32::from(total)),
        )
        .with_extra(ModifierExtra {
            slow_resist_bp: i16::try_from(stat.slow_resist_bp).unwrap_or(0),
            barrier_maximum: shield,
            ..Default::default()
        });
        self.remove_modifiers_where(c, RemovalReason::Replaced, |m| {
            m.kind.effect_id() == Ef::BEX_HOWLING_MASS
        });
        self.put_modifier(c, m_mod);
        if self.lv_int(c, &MASS.horror_release_threshold, lvl) > 0 {
            self.put_tag(
                c,
                c,
                Ab::BEX_HOWLING_MASS,
                Ef::BEX_HOWLING_MASS_HORROR_RETALIATE_TRACKER,
                Some(u32::from(total)),
            );
        }
        let drive_facing = self.aim_dir(c, pos, pos);
        push_capped(
            &mut self.bex.howling_masses,
            MAX_HOWLING_MASSES,
            HowlingMassState {
                caster: c,
                lvl,
                transform_ticks: xf,
                ticks_left: total,
                chewing_ticks: 0,
                barrier_remaining: Fixed::from_int(shield),
                shard_damage_acc: Fixed::ZERO,
                shard_releases: 0,
                shard_release_cd: 0,
                vel_x_milli: 0,
                vel_y_milli: 0,
                move_goal: None,
                drive_age: 0,
                drive_facing,
                last_pos: pos,
                swap: SlotSwap::default(),
            },
        );
        true
    }

    pub(crate) fn end_bex_howling_mass(&mut self, c: Entity) {
        self.disgorge_at(c, None, false);
        for m in take_where(&mut self.bex.howling_masses, |m| m.caster == c) {
            self.remove_modifiers_where(c, RemovalReason::Expired, |h| {
                matches!(
                    h.kind.effect_id(),
                    Ef::BEX_HOWLING_MASS
                        | Ef::BEX_HOWLING_MASS_TRANSFORM
                        | Ef::BEX_HOWLING_MASS_HORROR_RETALIATE_TRACKER
                )
            });
            self.restore_swap(c, Ab::BEX_ENGORGE, Ab::BEX_HOWLING_MASS, m.swap);
            self.ensure_stats(c);
            if !self.pathing_flight(c) {
                let r = self.lv_aoe(c, &MASS.tree_destroy_radius, m.lvl);
                self.settle_free_pathing_end(c, Some(r));
            }
        }
    }

    pub(crate) fn cast_bex_engorge(&mut self, c: Entity) -> bool {
        let Some(lvl) = self
            .bex
            .howling_masses
            .iter()
            .find(|m| m.caster == c)
            .map(|m| m.lvl)
        else {
            return false;
        };
        let (Some(pos), Some(side)) = (self.pos(c), self.team.get(c).copied()) else {
            return false;
        };
        if !self.alive(c) {
            return false;
        }

        let radius = self.ability_reach(c, Ab::BEX_ENGORGE, self.lv_int(c, &ENGORGE.radius, lvl));
        let dur = self.lv_ticks(c, &ENGORGE.engorge_duration, lvl).max(1) as u16;
        let shield_per = self.lv_int(c, &ENGORGE.shield_per_hero, lvl);
        let _kb_red = self.lv_int(c, &ENGORGE.knockback_reduction, lvl);

        let mut victims: Vec<Entity> = self
            .enemies_in(side, pos, radius, false)
            .into_iter()
            .filter(|&u| !self.is_debuff_immune(u))
            .collect();
        victims.truncate(MAX_ENGORGE_VICTIMS);
        let heroes = victims
            .iter()
            .filter(|&&v| self.kind.get(v) == Some(&UnitKind::Hero) && !self.wears_illusion(v))
            .count() as i32;
        self.extend_howling_mass(c, dur, shield_per * heroes);

        self.put_tag(c, c, Ab::BEX_ENGORGE, Ef::BEX_ENGORGE, Some(u32::from(dur)));
        for &v in &victims {
            self.cancel_action(v);
            self.put_tag(v, c, Ab::BEX_ENGORGE, Ef::BEX_ENGORGE_VICTIM, None);
            self.place_unit(v, pos, RelocationCause::Forced);
        }
        let move_dir = self.transform.get(c).map_or(Angle::default(), |t| t.facing);
        push_capped(
            &mut self.bex.engorges,
            MAX_ENGORGES,
            EngorgeState {
                caster: c,
                lvl,
                ticks_left: dur,
                victims,
                move_dir,
            },
        );
        true
    }

    fn extend_howling_mass(&mut self, c: Entity, extra: u16, bonus_barrier: i32) {
        if let Some(m) = self.bex.howling_masses.iter_mut().find(|m| m.caster == c) {
            m.ticks_left = m.ticks_left.saturating_add(extra);
            if bonus_barrier > 0 {
                m.barrier_remaining += Fixed::from_int(bonus_barrier);
            }
        }
        if let Some(mods) = self.modifiers.get_mut(c) {
            for h in mods.iter_mut() {
                if matches!(
                    h.kind.effect_id(),
                    Ef::BEX_HOWLING_MASS | Ef::BEX_HOWLING_MASS_HORROR_RETALIATE_TRACKER
                ) && let Some(left) = h.ticks_left.get()
                {
                    h.ticks_left =
                        crate::game::OptTicks::some(left.saturating_add(u32::from(extra)));
                    h.ticks_total = crate::game::OptTicks::from_option(
                        h.ticks_total.map(|t| t.saturating_add(u32::from(extra))),
                    );
                }
            }
        }
    }

    fn disgorge_at(&mut self, c: Entity, origin_override: Option<Vec2>, keep_caster: bool) {
        let active = take_where(&mut self.bex.engorges, |e| e.caster == c);
        if active.is_empty() {
            return;
        }
        if !keep_caster {
            self.clear_ef(c, Ef::BEX_ENGORGE);
        }
        let origin = origin_override
            .or_else(|| self.pos(c))
            .unwrap_or(Vec2::ZERO);
        for eng in active {
            let mut rng = self.rng.for_spell_choice(wire_id(c), self.tick, 32);
            for v in eng.victims {
                self.disgorge_victim(c, v, eng.lvl, origin, eng.move_dir, &mut rng);
            }
        }
    }

    fn disgorge_victim(
        &mut self,
        c: Entity,
        v: Entity,
        lvl: usize,
        origin: Vec2,
        base_dir: Angle,
        rng: &mut crate::game::rng::Stream,
    ) {
        self.clear_ef(v, Ef::BEX_ENGORGE_VICTIM);
        if !self.alive(v) {
            return;
        }
        self.ensure_stats(v);
        self.place_unit(v, origin, RelocationCause::Forced);

        let a_var = self.lv_int(c, &ENGORGE.knockback_enemy_angle_variance, lvl);
        let m_var = self.lv(c, &ENGORGE.knockback_magnitude_variance, lvl).0;
        let kb_dur = self
            .lv_ticks(c, &ENGORGE.knockback_enemy_duration, lvl)
            .max(1);
        let kb_dist = self.lv_int(c, &ENGORGE.knockback_enemy_distance, lvl);
        let _kb_h = self.lv_int(c, &ENGORGE.knockback_enemy_height, lvl);
        let off = if a_var > 0 {
            rng.below((a_var * 2 + 1) as u32) as i32 - a_var
        } else {
            0
        };
        let dir = Angle {
            brads: base_dir.brads.wrapping_add(deg_angle(off).brads),
        };
        let dist = if m_var > 0 {
            let pct = 1000 - m_var / 2 + rng.below(m_var.max(1) as u32) as i32;
            (i64::from(kb_dist) * i64::from(pct) / 1000).max(50) as i32
        } else {
            kb_dist
        };
        let res = self.put_resisted(
            v,
            c,
            Ab::BEX_ENGORGE,
            Mk::stat_mod(
                Ef::BEX_HOWLING_MASS_EJECTION_KNOCKBACK,
                StatDelta::ZERO,
                ModFlags::NONE,
            ),
            kb_dur,
        );
        let aim = clamp_to_map(point_ahead(origin, dir, rules::units(dist)));
        let speed = rules::units((i64::from(dist) * TPS / i64::from(res.max(1))).max(1) as i32);
        let mut push = self.push_from(c, Inflictor::Ability(Ab::BEX_ENGORGE), [origin, aim], speed);
        push.kind = PushKind::Displace;
        self.start_forced_motion(v, push);
        if !self.is_debuff_immune(v) {
            self.magic_hit(
                c,
                Ab::BEX_ENGORGE,
                v,
                self.lv_int(c, &ENGORGE.engorge_damage, lvl),
            );
            self.apply_bex_madness(
                c,
                v,
                self.lv_int(c, &ENGORGE.engorge_madness, lvl) * 1000,
                false,
            );
        }
    }

    // -------------------------------------------------------------------------
    // D (Scepter) — Tendril from Beyond (`bex_tendril` & `bex_tendril_strike`)
    // -------------------------------------------------------------------------

    pub(crate) fn cast_bex_tendril(&mut self, c: Entity, target: Target) -> bool {
        if !self.has_scepter(c) {
            return false;
        }
        let Some((from, to, _)) = self.validate_point_cast(c, Ab::BEX_TENDRIL, target, None) else {
            return false;
        };
        let spd = self.lv_int(c, &TENDRIL.spawn_projectile_speed, 0).max(1);
        let dist =
            (isqrt64((to - from).length_squared()) / i64::from(Fixed::from_int(1).raw)) as i32;
        let ticks = ((i64::from(dist) * TPS + i64::from(spd) - 1) / i64::from(spd)).max(1) as u16;
        push_capped(
            &mut self.bex.pending,
            MAX_PENDING,
            BexPending {
                caster: c,
                ticks_left: ticks,
                kind: BexPendingKind::Tendril { dest: to },
            },
        );
        true
    }

    pub(crate) fn cast_bex_tendril_strike(&mut self, c: Entity, target: Target) -> bool {
        let Some(origin) = self.pos(c) else {
            return false;
        };
        let aim = self.target_pos(target).unwrap_or(origin);
        let owner = self
            .bex
            .tendrils
            .iter()
            .find(|t| t.unit == c)
            .map_or(c, |t| t.caster);
        self.execute_tendril_strike(c, owner, aim);
        true
    }

    fn spawn_tendril(&mut self, c: Entity, dest: Vec2) {
        if !self.entities.contains(c) {
            return;
        }
        let dur = self.lv_ticks(c, &TENDRIL.ability_duration, 0).max(1);
        let hp = self.lv_int(c, &TENDRIL.tentacle_health, 0).max(1);
        let _hits = self.lv_int(c, &TENDRIL.hits_to_destroy_tooltip, 0);
        let cd = self.lv_ticks(c, &TENDRIL.initial_cooldown, 0).max(1) as u16;
        let u = self.spawn_bex_summon(
            c,
            Ab::BEX_TENDRIL,
            &BEX_TENDRIL_UNIT,
            dest,
            dur,
            MAX_TENDRILS,
        );
        if hp != BEX_TENDRIL_UNIT.max_hp {
            self.stat_bonus.insert(
                u,
                StatBonus {
                    max_hp: hp - BEX_TENDRIL_UNIT.max_hp,
                    ..Default::default()
                },
            );
        }
        self.put_tag(u, c, Ab::BEX_TENDRIL, Ef::BEX_TENDRIL_BEHAVIOR, None);
        self.ensure_stats(u);
        self.fill_pools(u);
        push_capped(
            &mut self.bex.tendrils,
            MAX_TENDRILS,
            TendrilUnit {
                unit: u,
                caster: c,
                cd_ticks: cd,
                windup_ticks: 0,
                windup_aim: None,
            },
        );
    }

    fn execute_tendril_strike(&mut self, tendril: Entity, owner: Entity, aim: Vec2) {
        let (Some(origin), Some(side)) = (self.pos(tendril), self.team.get(tendril).copied())
        else {
            return;
        };
        let range = self.lv_int(owner, &TENDRIL_STRIKE.strike_cast_range, 0);
        let r_raw = i64::from(
            self.ability_reach(
                owner,
                Ab::BEX_TENDRIL_STRIKE,
                self.lv_int(owner, &TENDRIL_STRIKE.strike_radius, 0),
            )
            .raw,
        );
        let (dmg, mad) = (
            self.lv_int(owner, &TENDRIL.damage, 0),
            self.lv_int(owner, &TENDRIL.madness_on_hit, 0),
        );
        let slow_base = self.lv_ticks(owner, &TENDRIL.slow_duration, 0).max(1);
        let slow_delta = self.laid_stat(Ef::BEX_TENDRIL_SLOW, owner, 0).delta;

        let dir = self.aim_dir(tendril, origin, aim);
        if let Some(t) = self.transform.get_mut(tendril) {
            t.facing = dir;
        }
        let end = clamp_to_map(point_ahead(origin, dir, rules::units(range)));

        let victims: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                self.valid_spell_hit_enemy(side, u, false)
                    && self.pos(u).is_some_and(|p| {
                        let pad = r_raw + i64::from(self.hull.get(u).map_or(0, |h| h.bound.raw));
                        dotaoss_core::segment_distance_squared(p, origin, end) <= pad * pad
                    })
            })
            .collect();
        for v in victims {
            // The tendril strikes with its own spell amplification, which it has none of.
            self.magic_hit(tendril, Ab::BEX_TENDRIL, v, dmg);
            self.apply_bex_madness(owner, v, mad * 1000, false);
            self.put_resisted(
                v,
                owner,
                Ab::BEX_TENDRIL_STRIKE,
                Mk::stat_mod(Ef::BEX_TENDRIL_SLOW, slow_delta, ModFlags::NONE),
                slow_base,
            );
        }
    }

    // -------------------------------------------------------------------------
    // Per-tick master driver
    // -------------------------------------------------------------------------

    #[inline(never)]
    pub(crate) fn tick_bex(&mut self) {
        if self.bex.is_idle() {
            return;
        }
        self.tick_bex_madness();
        self.tick_bex_pending();
        self.tick_bex_horrors_ai();
        self.tick_bex_grasps();
        self.tick_bex_grasp_pulls();
        self.tick_bex_shrieks();
        self.tick_bex_shriek_waves();
        self.tick_bex_howling_masses();
        self.tick_bex_engorges();
        self.tick_bex_tendrils();
    }

    fn tick_bex_madness(&mut self) {
        let mut keep = Vec::with_capacity(self.bex.madness.len());
        let mut drivers = Vec::new();
        for mut rec in std::mem::take(&mut self.bex.madness) {
            if !self.alive(rec.victim) || !self.has_effect(rec.victim, Ef::BEX_MADNESS_TRACKER) {
                continue;
            }
            let is_mad = self.has_effect(rec.victim, Ef::BEX_MADNESS_DEBUFF);
            if rec.decay_delay_ticks > 0 {
                rec.decay_delay_ticks -= 1;
            } else if !is_mad && !self.step_madness_decay(&mut rec) {
                continue;
            }
            if is_mad && !self.is_debuff_immune(rec.victim) && !self.is_out_of_world(rec.victim) {
                drivers.push((rec.caster, rec.victim));
            }
            keep.push(rec);
        }
        self.bex.madness = keep;
        for (c, v) in drivers {
            let mut cd = self
                .bex
                .madness
                .iter()
                .find(|r| r.victim == v)
                .map_or(0, |r| r.mad_attack_cd);
            self.drive_mad_victim(c, v, &mut cd);
            if let Some(r) = self.bex.madness.iter_mut().find(|r| r.victim == v) {
                r.mad_attack_cd = cd;
            }
        }
    }

    fn step_madness_decay(&mut self, rec: &mut MadnessRecord) -> bool {
        let tick_ms = self.lv(rec.caster, &MADNESS.tick_interval, 0).0.max(1);
        let rate = self.lv(rec.caster, &MADNESS.madness_recovery_rate, 0).0;
        let step = (i64::from(tick_ms) * TPS) as u32;
        rec.decay_acc_scaled = rec.decay_acc_scaled.saturating_add(1000);
        while rec.decay_acc_scaled >= step && rec.stacks_milli > 0 {
            rec.decay_acc_scaled -= step;
            rec.stacks_milli = (rec.stacks_milli
                - (i64::from(rate) * i64::from(tick_ms) / 1000).max(1) as i32)
                .max(0);
        }
        if rec.stacks_milli <= 0 {
            self.clear_ef(rec.victim, Ef::BEX_MADNESS_TRACKER);
            return false;
        }
        self.sync_madness_tracker(
            rec.caster,
            rec.victim,
            (rec.stacks_milli / 1000).max(1) as u16,
            10,
        );
        true
    }

    fn drive_mad_victim(&mut self, c: Entity, v: Entity, cd: &mut u16) {
        *cd = cd.saturating_sub(1);
        if self.held(v) || self.disarmed(v) || self.hexed(v) {
            return;
        }
        let (Some(vpos), Some(team), Some(vs)) = (
            self.pos(v),
            self.team.get(v).copied(),
            self.stats.get(v).copied(),
        ) else {
            return;
        };
        let reach = vs.attack_range;
        let search = Fixed {
            raw: reach
                .raw
                .saturating_add(rules::units(self.lv_int(c, &MADNESS.force_attack_buffer, 0)).raw),
        };

        if let Some((d2, ally, apos)) = self.find_mad_ally(v, team, vpos, search) {
            if d2 > i64::from(reach.raw) * i64::from(reach.raw) {
                let step = Fixed {
                    raw: (i64::from(vs.move_speed.raw) / TPS) as i32,
                };
                let next = self.clamp_forced_step(v, vpos, move_towards(vpos, apos, step));
                if let Some(t) = self.transform.get_mut(v) {
                    t.facing = facing_towards(vpos, apos);
                    t.step_to(next);
                }
                return;
            }
            if *cd == 0 {
                if let Some(t) = self.transform.get_mut(v) {
                    t.facing = facing_towards(vpos, apos);
                }
                self.deal_mad_hit(c, v, ally, &vs);
                *cd = Self::mad_interval(&vs);
            }
        } else if *cd == 0 {
            push_capped(
                &mut self.bex.pending,
                MAX_PENDING,
                BexPending {
                    caster: c,
                    ticks_left: SELF_STRIKE_TICKS as u16,
                    kind: BexPendingKind::SelfStrike { victim: v },
                },
            );
            *cd = Self::mad_interval(&vs);
        }
    }

    fn find_mad_ally(
        &self,
        v: Entity,
        team: Team,
        vpos: Vec2,
        search: Fixed,
    ) -> Option<(i64, Entity, Vec2)> {
        let max_d2 = i64::from(search.raw) * i64::from(search.raw);
        self.entities
            .iter()
            .filter(|&u| {
                u != v
                    && self.alive(u)
                    && self.team.get(u) == Some(&team)
                    && self.kind.get(u) == Some(&UnitKind::Hero)
                    && !self.is_out_of_world(u)
                    && !self.stats.get(u).is_some_and(|s| s.invulnerable)
                    && !self.attack_immune(u)
                    && self.can_see_of(v, u)
            })
            .filter_map(|u| {
                let p = self.pos(u)?;
                let d2 = p.distance_squared(vpos);
                (d2 <= max_d2).then_some((d2, u, p))
            })
            .min_by_key(|&(d2, u, _)| (d2, u))
    }

    /// Delivers Mad forced strike (35% physical + bonus magic) attributed to Bex under `bex_madness`.
    fn deal_mad_hit(&mut self, c: Entity, v: Entity, target: Entity, vs: &Stats) {
        let atk = vs.damage + self.roll_damage(vs.damage_spread, vs.roll_count);
        let phys = (i64::from(atk)
            * i64::from(self.lv_int(c, &MADNESS.attack_damage_pct, 0).max(0))
            / 100) as i32;
        if phys > 0 {
            self.hits.push_back(Hit {
                spell: false,
                ..Hit::spell_damage(
                    Some(c),
                    Some(Inflictor::Ability(Ab::BEX_MADNESS)),
                    target,
                    phys,
                    Dk::Physical,
                )
                .unamplified()
            });
        }
        let magic = self.lv_int(c, &MADNESS.bonus_magic_damage, 0);
        if magic > 0 {
            self.magic_hit(c, Ab::BEX_MADNESS, target, magic);
        }
        if target != v && !self.foes(v, target) {
            self.apply_bex_madness(
                c,
                target,
                self.lv_int(c, &MADNESS.victim_madness_on_hit, 0) * 1000,
                true,
            );
        }
    }

    fn mad_interval(s: &Stats) -> u16 {
        let period_ms =
            (i64::from(s.attack_time) * 100 / i64::from(s.attack_speed.to_int().max(20))).max(100);
        ((period_ms * TPS + 500) / 1000).max(3) as u16
    }

    fn tick_bex_pending(&mut self) {
        let (mut ready, mut keep) = (Vec::new(), Vec::new());
        for mut item in std::mem::take(&mut self.bex.pending) {
            if let BexPendingKind::HorrorGlob {
                from,
                to,
                ref mut elapsed,
                total,
                vision,
                ..
            } = item.kind
            {
                *elapsed = elapsed.saturating_add(1);
                if vision > 0
                    && let Some(side) = self.team.get(item.caster).copied()
                {
                    let (t, den) = (i64::from((*elapsed).min(total)), i64::from(total.max(1)));
                    let cur = Vec2 {
                        x: Fixed {
                            raw: (i64::from(from.x.raw)
                                + (i64::from(to.x.raw) - i64::from(from.x.raw)) * t / den)
                                as i32,
                        },
                        y: Fixed {
                            raw: (i64::from(from.y.raw)
                                + (i64::from(to.y.raw) - i64::from(from.y.raw)) * t / den)
                                as i32,
                        },
                    };
                    self.add_death_vision(side, cur, vision, vision, 2);
                }
            }
            if item.ticks_left <= 1 {
                ready.push(item);
            } else {
                item.ticks_left -= 1;
                keep.push(item);
            }
        }
        self.bex.pending = keep;
        for item in ready {
            match item.kind {
                BexPendingKind::HorrorGlob { lvl, from, to, .. } => {
                    self.detonate_horror_glob(item.caster, lvl, from, to)
                }
                BexPendingKind::Horror {
                    lvl,
                    lesser,
                    preferred,
                    dest,
                    lifetime,
                } => self.spawn_horror(item.caster, lvl, lesser, preferred, dest, lifetime),
                BexPendingKind::Tendril { dest } => self.spawn_tendril(item.caster, dest),
                BexPendingKind::SelfStrike { victim } => {
                    if let Some(stats) = self.stats.get(victim).copied()
                        && self.alive(victim)
                    {
                        self.deal_mad_hit(item.caster, victim, victim, &stats);
                    }
                }
            }
        }
    }

    fn tick_bex_horrors_ai(&mut self) {
        let mut alive = Vec::with_capacity(self.bex.horrors.len());
        for mut h in std::mem::take(&mut self.bex.horrors) {
            if !self.alive(h.unit) {
                continue;
            }
            if let (Some(pos), Some(side)) = (self.pos(h.unit), self.team.get(h.unit).copied()) {
                let search =
                    rules::units(self.lv_int(h.caster, &HORRORS.horror_search_radius, h.lvl));
                h.preferred = self.pick_horror_target(h.unit, h.preferred, side, pos, search);
                let ord = match h.preferred.and_then(|t| Some((t, self.pos(t)?))) {
                    Some((target, last_seen)) => UnitOrder::Attack { target, last_seen },
                    None => UnitOrder::Stand,
                };
                if let Some(o) = self.orders.get_mut(h.unit) {
                    o.current = ord;
                }
            }
            alive.push(h);
        }
        self.bex.horrors = alive;
    }

    fn pick_horror_target(
        &self,
        u: Entity,
        pref: Option<Entity>,
        side: Team,
        pos: Vec2,
        r: Fixed,
    ) -> Option<Entity> {
        let ok = |e: Entity| {
            self.alive(e)
                && self.can_see_of(u, e)
                && self.pos(e).is_some_and(|p| p.within(pos, r))
                && !self
                    .stats
                    .get(e)
                    .is_some_and(|s| s.invulnerable || s.out_of_world)
        };
        if let Some(t) = pref.filter(|&t| self.foes(u, t) && ok(t)) {
            return Some(t);
        }
        self.entities
            .iter()
            .filter(|&e| {
                self.team
                    .get(e)
                    .is_some_and(|&t| t != side && t != Team::Neutral)
                    && !matches!(self.kind.get(e), Some(UnitKind::Ward | UnitKind::Courier))
                    && ok(e)
            })
            .filter_map(|e| {
                let tier = match self.kind.get(e) {
                    Some(UnitKind::Hero) => 0u8,
                    Some(
                        UnitKind::Tower
                        | UnitKind::Barracks
                        | UnitKind::Ancient
                        | UnitKind::Fountain,
                    ) => 2u8,
                    _ => 1u8,
                };
                Some((tier, self.pos(e)?.distance_squared(pos), e))
            })
            .min()
            .map(|(_, _, e)| e)
    }

    fn tick_bex_grasps(&mut self) {
        let mut keep = Vec::new();
        for mut g in std::mem::take(&mut self.bex.grasps) {
            let expiring = g.elapsed.saturating_add(1) >= g.total;
            if !self.alive(g.ally)
                || (!expiring && !self.has_effect(g.ally, Ef::BEX_ELDRITCH_GRASP))
            {
                for v in g.victims {
                    self.clear_ef(v, Ef::BEX_ELDRITCH_GRASP_LATCH);
                }
                continue;
            }
            g.elapsed = g.elapsed.saturating_add(1);
            g.think_acc = g.think_acc.saturating_add(1);
            let ally_pos = self.pos(g.ally).unwrap_or(Vec2::ZERO);
            self.prune_grasp_victims(&mut g, ally_pos);
            self.tick_grasp_dot(&mut g);
            if g.elapsed >= g.total {
                self.start_grasp_pulls(g, ally_pos);
            } else {
                keep.push(g);
            }
        }
        self.bex.grasps = keep;
    }

    fn prune_grasp_victims(&mut self, g: &mut EldritchGraspState, ally_pos: Vec2) {
        if g.think_acc < self.lv_ticks(g.caster, &GRASP.think_interval, g.lvl).max(1) as u16 {
            return;
        }
        g.think_acc = 0;
        let latch_r = self.ability_reach(
            g.caster,
            Ab::BEX_ELDRITCH_GRASP,
            self.lv_int(g.caster, &GRASP.latch_range, g.lvl),
        );
        let mut still = Vec::with_capacity(g.victims.len());
        for v in g.victims.drain(..) {
            let ok = self.alive(v)
                && self.has_effect(v, Ef::BEX_ELDRITCH_GRASP_LATCH)
                && !self
                    .stats
                    .get(v)
                    .is_some_and(|s| s.invulnerable || s.out_of_world)
                && self.pos(v).is_some_and(|p| p.within(ally_pos, latch_r));
            if ok {
                still.push(v);
            } else {
                self.clear_ef(v, Ef::BEX_ELDRITCH_GRASP_LATCH);
            }
        }
        g.victims = still;
    }

    fn tick_grasp_dot(&mut self, g: &mut EldritchGraspState) {
        let count = self.lv_int(g.caster, &GRASP.latch_tick_count, g.lvl).max(1) as u8;
        let first = self
            .lv_ticks(g.caster, &GRASP.latch_first_tick_delay, g.lvl)
            .max(1) as u16;
        let due = first
            + ((u32::from(g.total.saturating_sub(first)) * u32::from(g.ticks_fired))
                / u32::from(count)) as u16;
        if g.ticks_fired >= count || g.elapsed < due {
            return;
        }
        g.ticks_fired += 1;
        let dur_ms = i64::from(self.lv(g.caster, &GRASP.duration, g.lvl).0);
        let dmg = (i64::from(self.lv_int(g.caster, &GRASP.damage_per_second, g.lvl)) * dur_ms
            / (1000 * i64::from(count))) as i32;
        let mad = (i64::from(self.lv_int(g.caster, &GRASP.madness_per_second, g.lvl)) * dur_ms
            / i64::from(count)) as i32;
        for &v in &g.victims {
            if self.alive(v) {
                self.magic_hit(g.caster, Ab::BEX_ELDRITCH_GRASP, v, dmg);
                self.apply_bex_madness(g.caster, v, mad, false);
            }
        }
    }

    fn start_grasp_pulls(&mut self, g: EldritchGraspState, ally_pos: Vec2) {
        let max_p = self.lv_ticks(g.caster, &GRASP.max_pull_time, g.lvl).max(1) as u16;
        for v in g.victims {
            self.clear_ef(v, Ef::BEX_ELDRITCH_GRASP_LATCH);
            if !self.alive(v) || self.is_debuff_immune(v) {
                continue;
            }
            self.put_tag(
                v,
                g.caster,
                Ab::BEX_ELDRITCH_GRASP,
                Ef::BEX_ELDRITCH_GRASP_PULL,
                Some(u32::from(max_p)),
            );
            push_capped(
                &mut self.bex.grasp_pulls,
                MAX_GRASP_PULLS,
                EldritchGraspPull {
                    caster: g.caster,
                    ally: g.ally,
                    victim: v,
                    lvl: g.lvl,
                    ticks_left: max_p,
                    last_ally_pos: ally_pos,
                },
            );
        }
    }

    fn tick_bex_grasp_pulls(&mut self) {
        let mut keep = Vec::new();
        for mut p in std::mem::take(&mut self.bex.grasp_pulls) {
            if !self.alive(p.victim)
                || !self.alive(p.ally)
                || !self.has_effect(p.victim, Ef::BEX_ELDRITCH_GRASP_PULL)
                || self.is_debuff_immune(p.victim)
            {
                self.clear_ef(p.victim, Ef::BEX_ELDRITCH_GRASP_PULL);
                continue;
            }
            let (Some(apos), Some(vpos)) = (self.pos(p.ally), self.pos(p.victim)) else {
                continue;
            };
            let break_d = rules::units(self.lv_int(p.caster, &GRASP.pull_break_distance, p.lvl));
            if !apos.within(p.last_ally_pos, break_d) {
                self.clear_ef(p.victim, Ef::BEX_ELDRITCH_GRASP_PULL);
                continue;
            }
            p.last_ally_pos = apos;
            let stop_r = rules::units(self.lv_int(p.caster, &GRASP.tentacle_pull_to_range, p.lvl));
            let step = rules::units(
                (self.lv_int(p.caster, &GRASP.pull_speed, p.lvl).max(1) / TPS as i32).max(1),
            );
            let next = move_towards(vpos, apos, step);
            if let Some(t) = self.transform.get_mut(p.victim) {
                t.step_to(clamp_to_map(next));
            }
            let arrived = next.within(apos, stop_r);
            p.ticks_left = p.ticks_left.saturating_sub(1);
            if arrived || p.ticks_left == 0 {
                self.finish_grasp_pull(p, next, arrived);
            } else {
                keep.push(p);
            }
        }
        self.bex.grasp_pulls = keep;
    }

    fn finish_grasp_pull(&mut self, p: EldritchGraspPull, next: Vec2, arrived: bool) {
        self.clear_ef(p.victim, Ef::BEX_ELDRITCH_GRASP_PULL);
        let clear = self
            .resolve_landing_as(self.landing_body(p.victim), next)
            .at;
        self.place_unit(p.victim, clear, RelocationCause::Forced);
        if !arrived {
            return;
        }
        self.magic_hit(
            p.caster,
            Ab::BEX_ELDRITCH_GRASP,
            p.victim,
            self.lv_int(p.caster, &GRASP.pull_damage, p.lvl),
        );
        self.apply_bex_madness(
            p.caster,
            p.victim,
            self.lv_int(p.caster, &GRASP.pull_madness, p.lvl) * 1000,
            false,
        );
        let stun_t = self.lv_ticks(p.caster, &GRASP.stun_duration, p.lvl);
        if stun_t > 0 {
            self.put_resisted(
                p.victim,
                p.caster,
                Ab::BEX_ELDRITCH_GRASP,
                Mk::Control {
                    control: Control::Stun,
                    effect: Ef::STUNNED,
                },
                stun_t,
            );
        }
    }

    fn tick_bex_shrieks(&mut self) {
        let mut keep = Vec::new();
        for mut s in std::mem::take(&mut self.bex.shrieks) {
            self.ensure_swap(s.caster, Ab::BEX_SHRIEK, Ab::BEX_SHRIEK_STOP, &mut s.swap);
            let ef = if s.radial {
                Ef::BEX_SHRIEK_RADIAL
            } else {
                Ef::BEX_SHRIEK
            };
            let stop = !self.alive(s.caster)
                || !self.has_effect(s.caster, ef)
                || self.held(s.caster)
                || self.silenced(s.caster)
                || self.hexed(s.caster)
                || self.feared(s.caster);
            if stop {
                self.finish_shriek(s);
                continue;
            }
            let Some(origin) = self.pos(s.caster) else {
                continue;
            };
            if !s.radial {
                self.steer_shriek_facing(&mut s, origin);
            }
            let count = self
                .lv_int(s.caster, &SHRIEK.projectile_count, s.lvl)
                .max(1) as u8;
            if s.waves_fired < count
                && s.elapsed
                    >= (u32::from(s.total) * u32::from(s.waves_fired) / u32::from(count)) as u16
            {
                s.waves_fired += 1;
                self.spawn_shriek_wave(&s, origin);
            }
            s.elapsed = s.elapsed.saturating_add(1);
            if s.elapsed >= s.total {
                self.finish_shriek(s);
            } else {
                keep.push(s);
            }
        }
        self.bex.shrieks = keep;
    }

    fn finish_shriek(&mut self, s: BexShriekState) {
        self.clear_ef(s.caster, Ef::BEX_SHRIEK);
        self.clear_ef(s.caster, Ef::BEX_SHRIEK_RADIAL);
        self.restore_swap(s.caster, Ab::BEX_SHRIEK_STOP, Ab::BEX_SHRIEK, s.swap);
    }

    fn steer_shriek_facing(&mut self, s: &mut BexShriekState, origin: Vec2) {
        if let Some(orders) = self.orders.get(s.caster).copied() {
            let aim = match orders.current {
                UnitOrder::Move { pos } | UnitOrder::AttackMove { pos } => Some(pos),
                UnitOrder::Attack { target, .. } | UnitOrder::Follow { target, .. } => {
                    self.pos(target)
                }
                _ => None,
            };
            if let Some(p) = aim
                && p != origin
            {
                s.desired_facing = facing_towards(origin, p);
            }
        }
        let step = (i64::from(self.lv_int(s.caster, &SHRIEK.turn_rate, s.lvl).max(1)) * 65_536
            / (360 * TPS))
            .max(1) as u16;
        s.facing = turn_towards(s.facing, s.desired_facing, step);
        if let Some(t) = self.transform.get_mut(s.caster) {
            t.facing = s.facing;
        }
    }

    fn spawn_shriek_wave(&mut self, s: &BexShriekState, origin: Vec2) {
        let (c, l) = (s.caster, s.lvl);
        let base = self.lv_int(c, &SHRIEK.damage, l);
        let pen = self.lv_int(c, &SHRIEK.radial_blast_penalty, l);
        let madness_milli = self.lv(c, &SHRIEK.madness, l).0;
        if s.radial {
            let Some(side) = self.team.get(c).copied() else {
                return;
            };
            let _spd = self.lv_int(c, &SHRIEK.radial_blast_speed, l);
            let _thick = self.lv_int(c, &SHRIEK.radial_blast_wave_thickness, l);
            let radius = self.ability_reach(
                c,
                Ab::BEX_SHRIEK,
                self.lv_int(c, &SHRIEK.radial_blast_radius, l),
            );
            let damage = base * (100 - pen) / 100;
            for v in self.enemies_in(side, origin, radius, false) {
                self.magic_hit(c, Ab::BEX_SHRIEK, v, damage);
                self.apply_bex_madness(c, v, madness_milli, false);
            }
            return;
        }
        let max_dist = self.reach_of(c, BEX_SHRIEK.cast_range[0]);
        let speed = self.lv_int(c, &SHRIEK.projectile_speed, l).max(1);
        let start_w = self.lv_int(c, &SHRIEK.projectile_width_start, l);
        let end_w = self
            .ability_reach(
                c,
                Ab::BEX_SHRIEK,
                self.lv_int(c, &SHRIEK.projectile_width_end, l),
            )
            .to_int();
        let vision = self.lv_int(c, &SHRIEK.projectile_vision, l);
        push_capped(
            &mut self.bex.shriek_waves,
            MAX_SHRIEK_WAVES,
            BexShriekWave {
                caster: c,
                origin,
                facing: s.facing,
                dist_traveled: 0,
                max_dist,
                speed,
                start_w,
                end_w,
                vision,
                damage: base,
                madness_milli,
                hit: Vec::new(),
            },
        );
    }

    fn tick_bex_shriek_waves(&mut self) {
        let mut keep = Vec::new();
        for mut w in std::mem::take(&mut self.bex.shriek_waves) {
            let prev = w.dist_traveled;
            w.dist_traveled = (w.dist_traveled + (w.speed / TPS as i32).max(1)).min(w.max_dist);
            let Some(side) = self.team.get(w.caster).copied() else {
                continue;
            };
            if w.vision > 0 {
                let tip = clamp_to_map(point_ahead(
                    w.origin,
                    w.facing,
                    rules::units(w.dist_traveled),
                ));
                self.add_death_vision(side, tip, w.vision, w.vision, 2);
            }
            let hits: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&u| {
                    !w.hit.contains(&u)
                        && self.valid_spell_hit_enemy(side, u, false)
                        && self.shriek_wave_hits(&w, prev, u)
                })
                .collect();
            for v in hits {
                if w.hit.len() < MAX_WAVE_HITS {
                    w.hit.push(v);
                }
                self.magic_hit(w.caster, Ab::BEX_SHRIEK, v, w.damage);
                self.apply_bex_madness(w.caster, v, w.madness_milli, false);
            }
            if w.dist_traveled < w.max_dist {
                keep.push(w);
            }
        }
        self.bex.shriek_waves = keep;
    }

    fn shriek_wave_hits(&self, w: &BexShriekWave, prev: i32, u: Entity) -> bool {
        let Some(vpos) = self.pos(u) else {
            return false;
        };
        let hull = i64::from(self.hull.get(u).map_or(0, |h| h.bound.to_int()));
        let a = point_ahead(w.origin, w.facing, rules::units(prev));
        let b = point_ahead(w.origin, w.facing, rules::units(w.dist_traveled));
        let half_w = i64::from(w.start_w)
            + (i64::from(w.end_w - w.start_w) * i64::from(w.dist_traveled))
                / i64::from(w.max_dist.max(1))
            + hull;
        let pad = half_w * i64::from(Fixed::from_int(1).raw);
        dotaoss_core::segment_distance_squared(vpos, a, b) <= pad * pad
    }

    fn tick_bex_howling_masses(&mut self) {
        let (mut keep, mut ended) = (Vec::new(), Vec::new());
        for mut m in std::mem::take(&mut self.bex.howling_masses) {
            self.ensure_swap(m.caster, Ab::BEX_HOWLING_MASS, Ab::BEX_ENGORGE, &mut m.swap);
            if !self.alive(m.caster) || !self.has_effect(m.caster, Ef::BEX_HOWLING_MASS) {
                ended.push(m);
                continue;
            }
            if m.transform_ticks > 0 {
                m.transform_ticks -= 1;
                m.ticks_left = m.ticks_left.saturating_sub(1);
                if let Some(p) = self.pos(m.caster) {
                    m.last_pos = p;
                }
                keep.push(m);
                continue;
            }
            let pos = self.step_mass_motion(&mut m);
            self.tick_mass_chew(&mut m, pos);
            self.tick_mass_shard(&mut m, pos);
            m.ticks_left = m.ticks_left.saturating_sub(1);
            if m.ticks_left == 0 {
                ended.push(m);
            } else {
                keep.push(m);
            }
        }
        self.bex.howling_masses = keep;
        for m in ended {
            self.bex.howling_masses.push(m);
            self.end_bex_howling_mass(m.caster);
        }
    }

    fn mass_drive_vector(
        &mut self,
        m: &mut HowlingMassState,
        cur: Vec2,
        base_force: i64,
    ) -> (i64, i64, i64, i64) {
        if let Some(o) = self.orders.get(m.caster).copied() {
            match o.current {
                UnitOrder::Move { pos } | UnitOrder::AttackMove { pos } => m.move_goal = Some(pos),
                UnitOrder::Follow { target, .. } | UnitOrder::Attack { target, .. } => {
                    m.move_goal = self.pos(target)
                }
                UnitOrder::Stand | UnitOrder::Hold => m.move_goal = None,
                _ => {}
            }
        }
        if let Some(goal) = m.move_goal {
            let (dx, dy) = (
                i64::from(goal.x.raw) - i64::from(cur.x.raw),
                i64::from(goal.y.raw) - i64::from(cur.y.raw),
            );
            let d = isqrt64(dx * dx + dy * dy);
            if d > i64::from(Fixed::from_int(16).raw) {
                let dir = facing_towards(cur, goal);
                if let Some(t) = self.transform.get_mut(m.caster) {
                    t.facing = dir;
                }
                let gap = dir.brads.wrapping_sub(m.drive_facing.brads);
                let delta = gap.min(gap.wrapping_neg());
                if m.drive_age == 0 || delta > 8192 {
                    m.drive_age = 0;
                    m.drive_facing = dir;
                }
                m.drive_age = m.drive_age.saturating_add(1);
                let pull_delay = self
                    .lv_ticks(m.caster, &MASS.tentacle_pull_delay, m.lvl)
                    .min(u32::from(u16::MAX)) as u16;
                let pull_ramp = self
                    .lv_ticks(m.caster, &MASS.tentacle_strength_ramp_time, m.lvl)
                    .clamp(1, u32::from(u16::MAX)) as u16;
                let spring_k = i64::from(self.lv(m.caster, &MASS.tentacle_spring_k, m.lvl).0);
                let max_dist = i64::from(self.lv_int(m.caster, &MASS.tentacle_max_distance, m.lvl));
                let rest_mult = i64::from(
                    self.lv(m.caster, &MASS.tentacle_initial_rest_length_mult, m.lvl)
                        .0,
                );
                let spring_force = spring_k * max_dist * (1000 - rest_mult) / 1_000_000;
                let spring = if m.drive_age <= pull_delay {
                    0
                } else {
                    spring_force * i64::from((m.drive_age - pull_delay).min(pull_ramp))
                        / i64::from(pull_ramp)
                };
                return (dx, dy, d, base_force + spring);
            }
            m.move_goal = None;
        }
        m.drive_age = 0;
        let dir = self.aim_dir(m.caster, cur, cur);
        let fwd = point_ahead(Vec2::ZERO, dir, rules::units(1000));
        let (dx, dy) = (i64::from(fwd.x.raw), i64::from(fwd.y.raw));
        (dx, dy, isqrt64(dx * dx + dy * dy).max(1), base_force)
    }

    fn step_mass_motion(&mut self, m: &mut HowlingMassState) -> Vec2 {
        let (c, l) = (m.caster, m.lvl);
        let cur = self.pos(c).unwrap_or(m.last_pos);
        let break_d = rules::units(self.lv_int(c, &MASS.break_distance, l).min(self.lv_int(
            c,
            &ENGORGE.break_distance,
            l,
        )));
        if !cur.within(m.last_pos, break_d) && self.is_bex_engorging(c) {
            self.disgorge_at(c, Some(m.last_pos), true);
        }
        let eng = self.is_bex_engorging(c);
        let max_v = i64::from(self.lv_int(c, &MASS.max_velocity, l).max(1)) * 1000;
        let force = i64::from(self.lv_int(c, &MASS.constant_movement_force, l));
        let cd_field = if eng {
            &MASS.resistance_coefficient_while_engorging
        } else {
            &MASS.resistance_coefficient
        };
        let cd = i64::from(self.lv(c, cd_field, l).0);
        let pow = self.lv(c, &MASS.resistance_power, l).0;
        let mass = i64::from(if eng {
            self.lv(c, &MASS.mass_while_engorging, l).0.max(1000)
        } else {
            1000
        });
        let can_move = !self.held(c) && !self.rooted(c);
        let drive = can_move.then(|| self.mass_drive_vector(m, cur, force));
        let (vx, vy) =
            integrate_mass_velocity((m.vel_x_milli, m.vel_y_milli), drive, mass, cd, pow, max_v);
        (m.vel_x_milli, m.vel_y_milli) = (vx, vy);

        let next = if (vx != 0 || vy != 0) && can_move {
            let unit = i64::from(Fixed::from_int(1).raw);
            let cand = clamp_to_map(Vec2 {
                x: Fixed {
                    raw: cur
                        .x
                        .raw
                        .saturating_add((i64::from(vx) * unit / (1000 * TPS)) as i32),
                },
                y: Fixed {
                    raw: cur
                        .y
                        .raw
                        .saturating_add((i64::from(vy) * unit / (1000 * TPS)) as i32),
                },
            });
            if let Some(t) = self.transform.get_mut(c) {
                t.step_to(cand);
            }
            cand
        } else {
            cur
        };
        let tree_r = self.lv_int(c, &MASS.tree_destroy_radius, l);
        if tree_r > 0 {
            self.fell_trees_along(cur, next, tree_r, c);
        }
        m.last_pos = next;
        next
    }

    fn tick_mass_chew(&mut self, m: &mut HowlingMassState, pos: Vec2) {
        let (c, l) = (m.caster, m.lvl);
        let rate_ms = self.lv(c, &MASS.damage_tick_rate, l).0.max(1);
        let elapsed = u32::from(m.chewing_ticks);
        m.chewing_ticks = m.chewing_ticks.saturating_add(1);
        if !beats(elapsed, period_of_ms(Ms(rate_ms as u32))) {
            return;
        }
        let Some(side) = self.team.get(c).copied() else {
            return;
        };
        let radius = self.ability_reach(
            c,
            Ab::BEX_HOWLING_MASS,
            self.lv_int(c, &MASS.damage_radius, l),
        );
        let dmg = (i64::from(self.lv_int(c, &MASS.damage_per_second, l)) * i64::from(rate_ms)
            / 1000) as i32;
        let mad =
            (i64::from(self.lv_int(c, &MASS.madness_per_second, l)) * i64::from(rate_ms)) as i32;
        for v in self.enemies_in(side, pos, radius, false) {
            self.magic_hit(c, Ab::BEX_HOWLING_MASS, v, dmg);
            self.apply_bex_madness(c, v, mad, false);
        }
    }

    fn tick_mass_shard(&mut self, m: &mut HowlingMassState, pos: Vec2) {
        m.shard_release_cd = m.shard_release_cd.saturating_sub(1);
        let (c, l) = (m.caster, m.lvl);
        let thr = self.lv_int(c, &MASS.horror_release_threshold, l);
        let cd = self.lv_ticks(c, &MASS.horror_release_interval, l).max(1) as u16;
        if thr <= 0 {
            return;
        }
        // What a blow leaves over the threshold is lost, not kept for the next one.
        let earned = m.shard_damage_acc.raw / Fixed::from_int(thr).raw;
        if earned > 0 {
            m.shard_damage_acc = Fixed::ZERO;
            m.shard_releases = m.shard_releases.saturating_add(earned as u16);
        }
        if m.shard_releases == 0 || m.shard_release_cd > 0 {
            return;
        }
        m.shard_releases -= 1;
        m.shard_release_cd = cd;
        let q = usize::from(
            self.carried_level(c, Ab::BEX_COSMIC_HORRORS)
                .saturating_sub(1),
        )
        .min(3);
        let min_r = self.lv_int(c, &HORRORS.horror_eject_range_min, q);
        let max_r = self
            .lv_int(c, &HORRORS.horror_eject_range_max, q)
            .max(min_r);
        let mut rng = self.rng.for_spell_choice(wire_id(c), self.tick, 48);
        let dist = min_r + rng.below((max_r - min_r + 1).max(1) as u32) as i32;
        let dest = clamp_to_map(point_ahead(
            pos,
            deg_angle(rng.below(360) as i32),
            rules::units(dist),
        ));
        let life = self.lv_ticks(c, &HORRORS.horror_lifetime, q).max(1) as u16;
        self.queue_horror(c, q, false, None, dest, life, 49);
    }

    fn tick_bex_engorges(&mut self) {
        let mut to_disgorge = Vec::new();
        let mut engorges = std::mem::take(&mut self.bex.engorges);
        for eng in &mut engorges {
            if !self.alive(eng.caster) || !self.has_effect(eng.caster, Ef::BEX_ENGORGE) {
                to_disgorge.push(eng.caster);
                continue;
            }
            if let Some(t) = self.transform.get(eng.caster).copied() {
                eng.move_dir = t.facing;
                for &v in &eng.victims {
                    if let Some(vt) = self.transform.get_mut(v) {
                        vt.step_to(t.pos);
                    }
                    if let Some(mods) = self.modifiers.get_mut(v) {
                        for h in mods.iter_mut() {
                            if h.kind.effect_id() == Ef::BEX_MADNESS_DEBUFF
                                && let Some(left) = h.ticks_left.get()
                            {
                                h.ticks_left = crate::game::OptTicks::some(left.saturating_add(1));
                            }
                        }
                    }
                }
            }
            eng.ticks_left = eng.ticks_left.saturating_sub(1);
            if eng.ticks_left == 0 {
                to_disgorge.push(eng.caster);
            }
        }
        self.bex.engorges = engorges;
        for c in to_disgorge {
            self.disgorge_at(c, None, false);
        }
    }

    fn tick_bex_tendrils(&mut self) {
        let mut keep = Vec::new();
        for mut t in std::mem::take(&mut self.bex.tendrils) {
            if !self.alive(t.unit) {
                continue;
            }
            if t.windup_ticks > 0 {
                t.windup_ticks -= 1;
                if t.windup_ticks == 0 {
                    if let Some(aim) = t.windup_aim.take() {
                        self.execute_tendril_strike(t.unit, t.caster, aim);
                    }
                    t.cd_ticks = BEX_TENDRIL_STRIKE
                        .cooldown
                        .first()
                        .map_or(45, |m| m.ticks().max(1)) as u16;
                }
            } else if t.cd_ticks > 0 {
                t.cd_ticks -= 1;
            } else if let Some(aim) = self.pick_tendril_aim(&t) {
                if let Some(tr) = self.transform.get_mut(t.unit)
                    && aim != tr.pos
                {
                    tr.facing = facing_towards(tr.pos, aim);
                }
                t.windup_ticks = BEX_TENDRIL_STRIKE
                    .cast_point
                    .first()
                    .map_or(11, |m| m.ticks().max(1)) as u16;
                t.windup_aim = Some(aim);
            }
            keep.push(t);
        }
        self.bex.tendrils = keep;
    }

    fn pick_tendril_aim(&self, t: &TendrilUnit) -> Option<Vec2> {
        let (origin, side) = (self.pos(t.unit)?, self.team.get(t.unit).copied()?);
        let reach = rules::units(self.lv_int(t.caster, &TENDRIL.attack_range, 0));
        self.enemies_in(side, origin, reach, false)
            .into_iter()
            .filter(|&u| self.can_see_of(t.unit, u))
            .map(|u| {
                let mad = self.bex_madness_stacks(u);
                let hero = u8::from(self.kind.get(u) == Some(&UnitKind::Hero));
                let d2 = self.pos(u).map_or(i64::MAX, |p| p.distance_squared(origin));
                (std::cmp::Reverse(mad), std::cmp::Reverse(hero), d2, u)
            })
            .min()
            .and_then(|(_, _, _, u)| self.pos(u))
    }

    #[inline(never)]
    pub(crate) fn teardown_bex(&mut self, entity: Entity, full: bool) {
        self.end_bex_shriek(entity);
        self.end_bex_howling_mass(entity);
        self.bex
            .madness
            .retain(|m| m.victim != entity && (!full || m.caster != entity));
        self.bex
            .horrors
            .retain(|h| h.unit != entity && (!full || h.caster != entity));
        self.bex
            .tendrils
            .retain(|t| t.unit != entity && (!full || t.caster != entity));
        self.bex
            .grasp_pulls
            .retain(|p| p.victim != entity && p.ally != entity);
        let mut dropped = Vec::new();
        self.bex.grasps.retain_mut(|g| {
            g.victims.retain(|&v| v != entity);
            if g.ally == entity || (full && g.caster == entity) {
                dropped.extend_from_slice(&g.victims);
                false
            } else {
                true
            }
        });
        for v in dropped {
            self.clear_ef(v, Ef::BEX_ELDRITCH_GRASP_LATCH);
        }
        for eng in &mut self.bex.engorges {
            eng.victims.retain(|&v| v != entity);
        }
        if full {
            self.bex.pending.retain(|p| p.caster != entity);
            self.bex.shriek_waves.retain(|w| w.caster != entity);
        }
    }
}

/// Applies Bex's Madness minimum attack range (600) and reports whether `BEX_COSMIC_HORROR_BEHAVIOR` is worn.
pub(super) fn post_derive_bex_stats(
    now: &mut Stats,
    modifiers: Option<&crate::game::Modifiers>,
) -> bool {
    let Some(row) = modifiers else { return false };
    let (mut mad, mut horror) = (false, false);
    for held in row.active() {
        match held.kind.effect_id() {
            Ef::BEX_MADNESS_DEBUFF => mad = true,
            Ef::BEX_COSMIC_HORROR_BEHAVIOR => horror = true,
            _ => {}
        }
    }
    if mad && !now.spell_immune {
        now.attack_range = now
            .attack_range
            .max(Fixed::from_int(MADNESS.attack_range_min.first().int()));
    }
    horror
}

/// Shares 50% of Bex's armor and magic resistance dynamically onto a Cosmic Horror.
pub(super) fn apply_bex_horror_shared_resistances(
    modifiers: &crate::engine::Table<crate::game::Modifiers>,
    stats: &mut crate::engine::Table<Stats>,
    horror: Entity,
) {
    let Some(caster) = modifiers.get(horror).and_then(|mods| {
        mods.active()
            .find(|h| h.kind.effect_id() == Ef::BEX_COSMIC_HORROR_BEHAVIOR)
            .and_then(|h| h.source)
    }) else {
        return;
    };
    let Some(owner) = stats.get(caster).copied() else {
        return;
    };
    let pct = HORRORS.horror_resistance_share_percent.first().int();
    if let Some(hs) = stats.get_mut(horror) {
        hs.armor += Fixed {
            raw: (i64::from(owner.armor.raw) * i64::from(pct) / 100) as i32,
        };
        hs.magic_resist = hs.magic_resist.both(owner.magic_resist.scaled(pct));
    }
}
