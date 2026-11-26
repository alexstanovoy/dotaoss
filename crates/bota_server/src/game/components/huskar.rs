//! World-level deterministic state for Huskar's Burning Spear independent stacks,
//! Berserker's Blood Shard delayed cleanse, and Life Break leaps.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::Fixed;

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent independent Burning Spear DoT instances across a match.
pub const MAX_BURNING_SPEARS: usize = 128;

/// Maximum concurrent Berserker's Blood Shard delayed cleanses across a match.
pub const MAX_BERSERKERS_SHARDS: usize = 16;

/// Maximum concurrent Life Break leaps across a match.
pub const MAX_LIFE_BREAK_LEAPS: usize = 16;

/// One independent stacking Burning Spear burn on `target`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BurningSpearStack {
    pub source: Entity,
    pub target: Entity,
    pub tick_damage: i32,
    pub remaining_ticks: u16,
    pub next_tick_in: u16,
    pub damage_amp_bp: i32,
}

state_hash!(BurningSpearStack {
    source,
    target,
    tick_damage,
    remaining_ticks,
    next_tick_in,
    damage_amp_bp
});

/// Pending Aghanim's Shard Berserker's Blood delayed heal on `unit` (Cauterize).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BerserkersShardPending {
    pub unit: Entity,
    pub remaining_ticks: u16,
    pub consumed_hp: Fixed,
    pub dispelled_debuffs: u8,
    pub heal_pct_per_debuff: u8,
}

state_hash!(BerserkersShardPending {
    unit,
    remaining_ticks,
    consumed_hp,
    dispelled_debuffs,
    heal_pct_per_debuff
});

/// Active Life Break charge leaping `caster` toward `target`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LifeBreakLeap {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub speed_per_tick: Fixed,
    pub remaining_ticks: u16,
    pub reflected: bool,
}

state_hash!(LifeBreakLeap {
    caster,
    target,
    level,
    speed_per_tick,
    remaining_ticks,
    reflected
});

/// Match-scoped Huskar runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HuskarState {
    pub burning_spears: Vec<BurningSpearStack>,
    pub shard_cleanses: Vec<BerserkersShardPending>,
    pub leaps: Vec<LifeBreakLeap>,
}

impl StateHash for HuskarState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.burning_spears.is_empty() && self.shard_cleanses.is_empty() && self.leaps.is_empty()
        {
            return;
        }
        fnv.u8(0xf7);
        self.burning_spears.state_hash(fnv);
        self.shard_cleanses.state_hash(fnv);
        self.leaps.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for HuskarState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            burning_spears: vec![BurningSpearStack {
                source: Entity::low(),
                target: Entity::high(),
                tick_damage: 12,
                remaining_ticks: 270,
                next_tick_in: 30,
                damage_amp_bp: 10_000,
            }],
            shard_cleanses: Vec::new(),
            leaps: Vec::new(),
        }
    }
}
