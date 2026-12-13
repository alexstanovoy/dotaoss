//! World-level deterministic state for Bristleback's passive rear-damage counter,
//! Aghanim's Scepter directional Quill Spray barrage, and Aghanim's Shard Hairball projectiles.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

pub const MAX_BB_COUNTERS: usize = 32;
pub const MAX_BB_BARRAGES: usize = 16;
pub const MAX_HAIRBALLS: usize = 16;

/// Tracks accumulated rear damage toward the next automatic Bristleback Quill Spray release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BristlebackCounter {
    pub owner: Entity,
    pub rear_damage: dotaoss_proto::Fixed,
    pub next_quill_tick: u32,
}

/// Active Aghanim's Scepter Bristleback directional Quill Spray barrage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BristlebackBarrage {
    pub owner: Entity,
    pub level: u8,
    pub sprays_left: u8,
    pub interval: u16,
    pub wait: u16,
    pub half_angle_brads: u16,
}

/// In-flight Aghanim's Shard Hairball point-targeted projectile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BristlebackHairball {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub target: Vec2,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub goo_stacks: u8,
    pub quill_stacks: u8,
}

/// Per-world Bristleback runtime state. Empty by default, contributing zero bytes to `StateHash`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xfd)]
pub struct BristlebackState {
    pub counters: Vec<BristlebackCounter>,
    pub barrages: Vec<BristlebackBarrage>,
    pub hairballs: Vec<BristlebackHairball>,
}

impl BristlebackState {
    pub fn is_empty(&self) -> bool {
        self.is_idle()
    }

    pub fn is_idle(&self) -> bool {
        let Self {
            counters,
            barrages,
            hairballs,
        } = self;
        counters.is_empty() && barrages.is_empty() && hairballs.is_empty()
    }
}
