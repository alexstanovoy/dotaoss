//! World-level deterministic state for Crystal Maiden's Scepter Freezing Field dwell timers
//! and Shard Crystal Clone slides. Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_core::{Buff, ModifierKind, Stat};
use dotaoss_proto::EffectId;

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState};

/// Maximum concurrent Crystal Clone hops across a match (bounded DoS cap).
pub const MAX_CLONE_HOPS: usize = 64;

/// Maximum concurrent Glacial Guard physical barrier chunks across a match (bounded DoS cap).
pub const MAX_GLACIAL_GUARD_CHUNKS: usize = 128;

/// Constructs a `StatBuff` modifier kind for Crystal Maiden's slows and aura.
pub fn cm_stat_buff(
    effect: EffectId,
    stats: &[(Stat, i32)],
    undispellable: bool,
) -> crate::game::StatBuff {
    crate::game::StatBuff {
        effect,
        buff: Buff::flat(stats),
        undispellable,
    }
}

/// Constructs Glacial Guard's physical damage barrier modifier kind.
pub fn glacial_guard_barrier(left: i32) -> ModifierKind {
    ModifierKind::Barrier {
        effect: EffectId::CRYSTAL_NOVA_BARRIER,
        dispel: dotaoss_core::Dispel::Basic,
        kind: dotaoss_core::BarrierKind::Physical,
        remaining: left,
    }
}

/// Constructs a Frostbite modifier kind.
pub fn frostbite_mod(tick_damage: i32, since: u32) -> ModifierKind {
    ModifierKind::Frostbite {
        tick_damage,
        beats_done: 0,
        since,
    }
}

/// Constructs an active Freezing Field modifier kind.
pub fn freezing_field_mod(level: u8, since: u32, scepter: bool, damage: i32) -> ModifierKind {
    ModifierKind::FreezingField {
        level,
        since,
        explosions_done: 0,
        scepter,
        damage,
    }
}

/// Tracks how many consecutive ticks an enemy has stood inside a Scepter Freezing Field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FreezingFieldDwell {
    pub caster: Entity,
    pub target: Entity,
    pub ticks_inside: u16,
}

/// Active Crystal Clone slide on Crystal Maiden (`275` units over `0.3s` = `9` ticks).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CrystalCloneHop {
    pub unit: Entity,
    pub dir_brads: u16,
    pub distance: i32,
    pub total_ticks: u16,
    pub step_done: u16,
}

impl CrystalCloneHop {
    pub fn new(unit: Entity, dir_brads: u16, distance: i32, total_ticks: u16) -> Self {
        Self {
            unit,
            dir_brads,
            distance,
            total_ticks,
            step_done: 0,
        }
    }

    /// Returns the world-unit step for this tick and advances `step_done`.
    pub fn next_delta(&mut self) -> Option<i32> {
        if self.total_ticks == 0 || self.step_done >= self.total_ticks {
            return None;
        }
        let (d, t, s) = (
            i64::from(self.distance),
            i64::from(self.total_ticks),
            i64::from(self.step_done),
        );
        self.step_done += 1;
        Some((d * (s + 1) / t - d * s / t) as i32)
    }
}

/// One spell's 8.0 s Glacial Guard physical barrier contribution folded into Crystal Maiden's
/// single `CRYSTAL_NOVA_BARRIER` modifier row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GlacialGuardChunk {
    pub owner: Entity,
    pub remaining: i32,
    pub expires_at: u32,
}

/// Match-scoped Crystal Maiden runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Crystal Maiden preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState, StateHash)]
pub struct CrystalMaidenState {
    #[state_hash(ext = 0xe8)]
    pub freezing_field_dwell: Vec<FreezingFieldDwell>,
    #[state_hash(ext = 0xe9)]
    pub clone_hops: Vec<CrystalCloneHop>,
    #[state_hash(ext = 0xea)]
    pub barrier_chunks: Vec<GlacialGuardChunk>,
}
