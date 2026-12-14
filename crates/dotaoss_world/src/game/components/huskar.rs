//! World-level deterministic state for Huskar's Burning Spear independent stacks,
//! Berserker's Blood Shard delayed cleanse, and Life Break leaps.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::Fixed;

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent independent Burning Spear DoT instances across a match.
pub const MAX_BURNING_SPEARS: usize = 128;

/// Maximum concurrent Berserker's Blood Shard delayed cleanses across a match.
pub const MAX_BERSERKERS_SHARDS: usize = 16;

/// Maximum concurrent Life Break leaps across a match.
pub const MAX_LIFE_BREAK_LEAPS: usize = 16;

/// One independent stacking Burning Spear burn on `target`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BurningSpearStack {
    pub source: Entity,
    pub target: Entity,
    pub tick_damage: i32,
    pub remaining_ticks: u16,
    pub next_tick_in: u16,
    pub damage_amp_bp: i32,
}

/// Pending Aghanim's Shard Berserker's Blood delayed heal on `unit` (Cauterize).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BerserkersShardPending {
    pub unit: Entity,
    pub remaining_ticks: u16,
    pub consumed_hp: Fixed,
    pub dispelled_debuffs: u8,
    pub heal_pct_per_debuff: u8,
}

/// Active Life Break charge leaping `caster` toward `target`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LifeBreakLeap {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub speed_per_tick: Fixed,
    pub remaining_ticks: u16,
    pub reflected: bool,
    pub dmg_milli: i32,
    pub cost_milli: i32,
    pub slow_ticks: u16,
    pub taunt_ticks: u16,
}

/// Match-scoped Huskar runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xf7)]
pub struct HuskarState {
    pub burning_spears: Vec<BurningSpearStack>,
    pub shard_cleanses: Vec<BerserkersShardPending>,
    pub leaps: Vec<LifeBreakLeap>,
}

impl HuskarState {
    pub fn is_idle(&self) -> bool {
        let Self {
            burning_spears,
            shard_cleanses,
            leaps,
        } = self;
        burning_spears.is_empty() && shard_cleanses.is_empty() && leaps.is_empty()
    }
}
