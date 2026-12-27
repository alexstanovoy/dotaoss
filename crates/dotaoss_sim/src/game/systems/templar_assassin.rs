//! Templar Assassin (`npc_dota_hero_templar_assassin`):
//! - Q — Refraction (`templar_assassin_refraction`)
//! - W — Meld (`templar_assassin_meld`)
//! - E — Psi Blades (`templar_assassin_psi_blades`)
//! - D — Trap (`templar_assassin_trap`, linked sub-ability of Psionic Trap)
//! - F (Scepter) — Psionic Projection (`templar_assassin_trap_teleport`)
//! - R — Psionic Trap (`templar_assassin_psionic_trap`)
//! - Innate — Inner Peace (`templar_assassin_inner_peace`)

use dotaoss_core::{Laying, ModFlags, ModifierKind as Mk};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Vec2};

use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::{IdleState, World};
use dotaoss_core::heroes::templar_assassin::data::TEMPLAR_ASSASSIN_REFRACTION_V;

/// Hard global cap on active Psionic Traps across all owners.
pub const MAX_PSIONIC_TRAPS: usize = 64;

/// Active Psionic Trap ward tracked by [`TemplarAssassinState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct PsionicTrapEntry {
    pub unit: Entity,
    pub owner: Entity,
    pub pos: Vec2,
    pub level: u8,
    pub age_ticks: u16,
    pub faded: bool,
}

/// Stationary anchor for an active Meld buff.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct MeldAnchor {
    pub unit: Entity,
    pub pos: Vec2,
}

/// Per-unit stationary timer for the Inner Peace innate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct MeditationState {
    pub unit: Entity,
    pub pos: Vec2,
    pub still_ticks: u16,
}

/// Active Psionic Projection channel target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct ProjectionChannel {
    pub caster: Entity,
    pub trap: Entity,
}

/// Runtime state for Templar Assassin abilities. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState)]
pub struct TemplarAssassinState {
    pub traps: Vec<PsionicTrapEntry>,
    pub meld_anchors: Vec<MeldAnchor>,
    pub meditations: Vec<MeditationState>,
    pub projections: Vec<ProjectionChannel>,
}

impl StateHash for TemplarAssassinState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.traps.is_empty()
            && self.meld_anchors.is_empty()
            && self.meditations.is_empty()
            && self.projections.is_empty()
        {
            return;
        }
        fnv.u8(0x7a);
        (self.traps.len() as u32).state_hash(fnv);
        for t in &self.traps {
            t.unit.state_hash(fnv);
            t.owner.state_hash(fnv);
            t.pos.state_hash(fnv);
            t.level.state_hash(fnv);
            t.age_ticks.state_hash(fnv);
            t.faded.state_hash(fnv);
        }
        (self.meld_anchors.len() as u32).state_hash(fnv);
        for m in &self.meld_anchors {
            m.unit.state_hash(fnv);
            m.pos.state_hash(fnv);
        }
        (self.meditations.len() as u32).state_hash(fnv);
        for m in &self.meditations {
            m.unit.state_hash(fnv);
            m.pos.state_hash(fnv);
            m.still_ticks.state_hash(fnv);
        }
        (self.projections.len() as u32).state_hash(fnv);
        for p in &self.projections {
            p.caster.state_hash(fnv);
            p.trap.state_hash(fnv);
        }
    }
}

pub fn dist_sq_i64(a: Vec2, b: Vec2) -> i64 {
    let dx = i64::from(a.x.raw) - i64::from(b.x.raw);
    let dy = i64::from(a.y.raw) - i64::from(b.y.raw);
    dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
}

pub fn meld_armor(reduction: i16) -> dotaoss_core::DeltaModifier {
    let kept = [i32::from(reduction)];
    let laying = Laying::unbonused(0).with_kept(&kept);
    Mk::stat_mod_stackable(
        Ef::MELD_ARMOR,
        World::effect_stat(Ef::MELD_ARMOR, &laying).delta,
        ModFlags::NONE,
    )
}

impl World {
    /// Whether `unit` currently has Shard-enabled `cast_while_disabled` on Refraction.
    pub fn can_cast_refraction_while_disabled(&self, unit: Entity, id: Ab) -> bool {
        if id != Ab::REFRACTION {
            return false;
        }
        let lvl = self.carried_level(unit, Ab::REFRACTION);
        if lvl == 0 {
            return false;
        }
        self.lv_int(
            unit,
            &TEMPLAR_ASSASSIN_REFRACTION_V.cast_while_disabled,
            usize::from(lvl - 1).min(3),
        ) > 0
    }
    pub fn is_psionic_trap(&self, unit: Entity) -> bool {
        self.templar_assassin
            .traps
            .iter()
            .any(|trap| trap.unit == unit)
    }
}
