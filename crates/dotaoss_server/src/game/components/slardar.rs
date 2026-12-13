//! Slardar's Water Puddles and Corrosive Haze trails. Contributes zero bytes to the state hash when empty.

use dotaoss_proto::{Fixed, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent Water Puddles across a match (bounded DoS cap).
pub const MAX_SLARDAR_PUDDLES: usize = 32;

/// Maximum concurrent Corrosive Haze puddle trail trackers across a match (bounded DoS cap).
pub const MAX_HAZE_TRAILS: usize = 16;

/// Tracks a Corrosive Haze target so it leaves temporary Water Puddles as it moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HazeTrail {
    pub caster: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub puddle_radius: Fixed,
    pub puddle_ticks: u32,
}

/// Match-scoped Slardar runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xfb)]
pub struct SlardarState {
    pub haze_trails: Vec<HazeTrail>,
}

impl SlardarState {
    pub fn is_idle(&self) -> bool {
        self.haze_trails.is_empty()
    }
}
