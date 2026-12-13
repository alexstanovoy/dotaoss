//! World-level deterministic state for Tidehunter's Dead in the Water anchors,
//! Leviathan's Catch fish, and even-level innate tracking. Contributes zero bytes
//! to `World`'s state hash when empty.

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::Entity;

/// Shared Gush impact parameters carried by both unit-target projectile and Scepter ground wave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GushPayload {
    pub damage: i32,
    pub slow_pct: i32,
    pub armor_reduction: i32,
    pub duration_ticks: u32,
    pub damage_amp_bp: i32,
}

/// An active Dead in the Water leash linking a victim hero to its destructible anchor unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeadInTheWaterLink {
    pub caster: Entity,
    pub victim: Entity,
    pub anchor: Entity,
    pub chain_length: i32,
}

/// A spawned Leviathan's Catch fish waiting to be eaten by Tidehunter or destroyed by enemies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LeviathanFish {
    pub owner: Entity,
    pub entity: Entity,
}

/// Tracks the highest even hero level already awarded to a Tidehunter entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EvenLevelMark {
    pub hero: Entity,
    pub awarded_pairs: u8,
}

/// Match-scoped Tidehunter runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Tidehunter preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct TidehunterState {
    pub anchors: Vec<DeadInTheWaterLink>,
    pub fish: Vec<LeviathanFish>,
    pub even_levels: Vec<EvenLevelMark>,
}

impl TidehunterState {
    pub fn is_idle(&self) -> bool {
        let Self {
            anchors,
            fish,
            even_levels,
        } = self;
        anchors.is_empty() && fish.is_empty() && even_levels.is_empty()
    }

    /// Removes any existing anchor link for `victim`, returning the stale anchor entities.
    pub fn take_victim_anchors(&mut self, victim: Entity) -> Vec<Entity> {
        let mut stale = Vec::new();
        self.anchors.retain(|l| {
            if l.victim == victim {
                stale.push(l.anchor);
                false
            } else {
                true
            }
        });
        stale
    }

    /// Returns how many new even-level pairs `hero` has reached at `level`, updating the record.
    pub fn advance_even_pairs(&mut self, hero: Entity, level: u8) -> u32 {
        let pairs = level / 2;
        if let Some(entry) = self.even_levels.iter_mut().find(|m| m.hero == hero) {
            if pairs > entry.awarded_pairs {
                let delta = u32::from(pairs - entry.awarded_pairs);
                entry.awarded_pairs = pairs;
                return delta;
            }
            return 0;
        }
        self.even_levels.push(EvenLevelMark {
            hero,
            awarded_pairs: pairs,
        });
        u32::from(pairs)
    }
}

/// Accumulates player-owned damage on a `KrakenShell` modifier; returns `true` when crossing `threshold`.
pub fn accumulate_kraken_damage(
    mods: &mut crate::game::Modifiers,
    amount: i32,
    threshold: i32,
    tick: u32,
) -> bool {
    let Some(held) = mods
        .0
        .iter_mut()
        .find(|m| matches!(m.kind, dotaoss_core::ModifierKind::KrakenShell { .. }))
    else {
        return false;
    };
    let dotaoss_core::ModifierKind::KrakenShell {
        accumulated,
        reset_at,
    } = &mut held.kind
    else {
        return false;
    };
    let base = if tick >= *reset_at {
        0
    } else {
        i32::from(*accumulated)
    };
    let next = base.saturating_add(amount);
    if next >= threshold {
        *accumulated = 0;
        *reset_at = 0;
        true
    } else {
        *accumulated = next.clamp(0, i32::from(u16::MAX)) as u16;
        *reset_at = tick.saturating_add(dotaoss_core::rules::KRAKEN_SHELL_RESET_TICKS);
        false
    }
}

/// Updates the `dragging` flag on all active `DeadInTheWater` modifiers on a victim.
pub fn set_anchor_dragging(mods: &mut crate::game::Modifiers, drag: bool) {
    for h in mods.0.iter_mut() {
        if let dotaoss_core::ModifierKind::DeadInTheWater { dragging, .. } = &mut h.kind {
            *dragging = drag;
        }
    }
}

/// Returns whether an inflictor is one of Tidehunter's debuff abilities for Leviathan's Catch.
pub fn is_tide_debuff_inflictor(inf: Option<dotaoss_proto::Inflictor>) -> bool {
    matches!(
        inf,
        Some(dotaoss_proto::Inflictor::Ability(
            dotaoss_proto::AbilityId::GUSH
                | dotaoss_proto::AbilityId::ANCHOR_SMASH
                | dotaoss_proto::AbilityId::RAVAGE
                | dotaoss_proto::AbilityId::DEAD_IN_THE_WATER
        ))
    )
}

impl StateHash for TidehunterState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.anchors.is_empty() {
            fnv.u8(0xcc);
            self.anchors.state_hash(fnv);
        }
        if !self.fish.is_empty() {
            fnv.u8(0xcd);
            self.fish.state_hash(fnv);
        }
        if !self.even_levels.is_empty() {
            fnv.u8(0xce);
            self.even_levels.state_hash(fnv);
        }
    }
}
