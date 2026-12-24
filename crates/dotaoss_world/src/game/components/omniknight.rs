//! World-level deterministic state for Omniknight's Aghanim's Shard delayed Purification recast.
//! Contributes zero bytes to `World`'s state hash when empty.

use crate::engine::{Specimen, StateHash};
use crate::game::{CastOrigin, Entity, IdleState};

/// Maximum concurrent pending Shard Purification recasts (bounded DoS cap).
pub const MAX_PENDING_PURIFICATIONS: usize = 16;

/// Delayed Aghanim's Shard Purification recast waiting for its `fire_tick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingPurification {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub heal: i32,
    pub radius: i32,
    pub origin: CastOrigin,
    pub fire_tick: u32,
}

/// World-level deterministic runtime state for Omniknight.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0xc7)]
pub struct OmniknightState {
    pub pending_purifications: Vec<PendingPurification>,
}
