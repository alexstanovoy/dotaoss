//! Bex & Bogg (`npc_dota_hero_bex`) — Dota 7.42a build 7029:
//! - Innate: Mouth of Madness (`bex_madness`, breakable, strong-dispellable Madness buildup & Mad state)
//! - Q: Cosmic Horrors (`bex_cosmic_horrors`, Shard split into Lesser Cosmic Horrors)
//! - W: Eldritch Grasp (`bex_eldritch_grasp`, ally-anchored latch, slow, reveal, DoT & pull)
//! - E: Shriek of Shuggoth (`bex_shriek` + `bex_shriek_stop`, cone waves or radial waves in Howling Mass)
//! - R: The Howling Mass (`bex_howling_mass`, barrier, Newtonian rolling, chew aura, Shard retaliation)
//!      + Engorge (`bex_engorge`, swallow enemies, pause Madness, extend Mass, disgorge knockback)
//! - D (Scepter): Tendril from Beyond (`bex_tendril` + `bex_tendril_strike`, pip ward slamming highest-Madness line)

use dotaoss_core::heroes::bex::data::{BEX_COSMIC_HORRORS_V as HORRORS, BEX_MADNESS_V as MADNESS};
use dotaoss_core::{isqrt64, rules};
use dotaoss_proto::{AbilityId as Ab, Angle, EffectId as Ef, Fixed, RejectReason, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, PoolId, Stats, World};

pub const MAX_MADNESS: usize = 64;
pub const MAX_PENDING: usize = 160;
pub const MAX_HORRORS: usize = 128;
pub const MAX_GRASPS: usize = 32;
pub const MAX_GRASP_PULLS: usize = 64;
pub const MAX_SHRIEKS: usize = 16;
pub const MAX_SHRIEK_WAVES: usize = 128;
pub const MAX_HOWLING_MASSES: usize = 16;
pub const MAX_ENGORGES: usize = 16;
pub const MAX_TENDRILS: usize = 16;
pub const MAX_WAVE_HITS: usize = 64;
pub const MAX_GRASP_VICTIMS: usize = 32;
pub const MAX_ENGORGE_VICTIMS: usize = 32;
pub const TPS: i64 = rules::TICKS_PER_SECOND as i64;

pub fn deg_angle(deg: i32) -> Angle {
    Angle {
        brads: ((i64::from(deg) * 65_536 / 360) & 0xFFFF) as u16,
    }
}

pub fn take_where<T>(list: &mut Vec<T>, pred: impl Fn(&T) -> bool) -> Vec<T> {
    let (out, keep): (Vec<_>, Vec<_>) = list.drain(..).partition(pred);
    *list = keep;
    out
}

pub fn integrate_mass_velocity(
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
pub struct DeferredMadness {
    pub caster: Entity,
    pub victim: Entity,
    pub amt_milli: i32,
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
    pub barrier_pool: Option<PoolId>,
    pub shard_damage_acc: Fixed,
    pub shard_releases: u16,
    pub shard_release_cd: u16,
    pub vel_x_milli: i32,
    pub vel_y_milli: i32,
    pub move_goal: Option<Vec2>,
    pub drive_age: u16,
    pub drive_facing: Angle,
    pub last_pos: Vec2,
    pub anchor: Vec2,
    pub swap: SlotSwap,
}

impl HowlingMassState {
    /// Accumulates Shard retaliation damage from drained barrier pools without reading barrier
    /// storage directly.
    pub fn record_drained(masses: &mut [Self], drained: &[(PoolId, Fixed)]) {
        for &(pool, amount) in drained {
            if let Some(m) = masses.iter_mut().find(|m| m.barrier_pool == Some(pool)) {
                m.shard_damage_acc.raw = m.shard_damage_acc.raw.saturating_add(amount.raw);
            }
        }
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
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x5E)]
pub struct BexState {
    pub madness: Vec<MadnessRecord>,
    pub deferred_madness: Vec<DeferredMadness>,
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

/// Applies Bex's Madness minimum attack range (600) and reports whether `BEX_COSMIC_HORROR_BEHAVIOR` is worn.
pub fn post_derive_bex_stats(now: &mut Stats, modifiers: Option<&crate::game::Modifiers>) -> bool {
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
pub fn apply_bex_horror_shared_resistances(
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

impl World {
    pub fn bex_owns_movement(&self, u: Entity) -> bool {
        self.bex.shrieks.iter().any(|s| s.caster == u && !s.radial)
            || self.is_bex_howling_mass(u)
            || self.bex.grasp_pulls.iter().any(|p| p.victim == u)
            || (self.has_effect(u, Ef::BEX_MADNESS_DEBUFF) && !self.is_debuff_immune(u))
    }
    pub fn bex_allows_cast_facing(&self, u: Entity) -> bool {
        self.is_bex_howling_mass(u)
            && !self.bex.shrieks.iter().any(|s| s.caster == u && !s.radial)
            && !self.has_effect(u, Ef::BEX_MADNESS_DEBUFF)
    }
    pub fn bex_horror_building_damage_pct(&self, attacker: Entity) -> i32 {
        let c = self
            .bex
            .horrors
            .iter()
            .find(|h| h.unit == attacker)
            .map_or(attacker, |h| h.caster);
        self.lv_int(c, &HORRORS.building_damage_multiplier, 0)
    }
    pub fn bex_effective_targeting(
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
    pub fn bex_refusal(&self, u: Entity, ab: Ab) -> Option<RejectReason> {
        let bad = (ab == Ab::BEX_SHRIEK_STOP && !self.is_bex_shrieking(u))
            || (ab == Ab::BEX_ENGORGE && !self.is_bex_howling_mass(u))
            || (ab == Ab::BEX_TENDRIL && !self.has_scepter(u));
        bad.then_some(RejectReason::NotCastable)
    }
    pub fn put_resisted(
        &mut self,
        on: Entity,
        by: Entity,
        ab: Ab,
        kind: impl Into<dotaoss_core::DeltaModifier>,
        base: u32,
    ) -> u32 {
        let dm = kind.into();
        let dur = self.resisted_ticks_on(on, Some(by), dm.kind, base);
        self.lay_stat_mod(on, dm, by, ab, dur);
        dur
    }
    pub fn finish_bex_slot_cast(&mut self, caster: Entity, ability: Ab) {
        let (from, to, already_swapped) = match ability {
            Ab::BEX_SHRIEK => {
                let Some(s) = self.bex.shrieks.iter().find(|s| s.caster == caster) else {
                    return;
                };
                (Ab::BEX_SHRIEK, Ab::BEX_SHRIEK_STOP, s.swap.swapped)
            }
            Ab::BEX_HOWLING_MASS => {
                let Some(m) = self.bex.howling_masses.iter().find(|m| m.caster == caster) else {
                    return;
                };
                (Ab::BEX_HOWLING_MASS, Ab::BEX_ENGORGE, m.swap.swapped)
            }
            _ => return,
        };
        if already_swapped {
            return;
        }
        let can_swap = self.abilities.get(caster).is_some_and(|book| {
            book.slots.iter().all(|slot| slot.id != to)
                && book.slots.iter().enumerate().any(|(at, slot)| {
                    slot.id == from
                        && !matches!(
                            book.provenance(at),
                            crate::game::SlotProvenance::Stolen { .. }
                        )
                })
        });
        if !can_swap {
            return;
        }
        let cd_end = self.swap_ability_slot_in(caster, from, to);
        let swap = match ability {
            Ab::BEX_SHRIEK => self
                .bex
                .shrieks
                .iter_mut()
                .find(|s| s.caster == caster)
                .map(|s| &mut s.swap),
            Ab::BEX_HOWLING_MASS => self
                .bex
                .howling_masses
                .iter_mut()
                .find(|m| m.caster == caster)
                .map(|m| &mut m.swap),
            _ => None,
        };
        if let Some(swap) = swap {
            swap.cd_end = cd_end;
            swap.swapped = true;
        }
    }

    pub fn mad_interval(s: &Stats) -> u16 {
        let period_ms =
            (i64::from(s.attack_time) * 100 / i64::from(s.attack_speed.to_int().max(20))).max(100);
        ((period_ms * TPS + 500) / 1000).max(3) as u16
    }
}
