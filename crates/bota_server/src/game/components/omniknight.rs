//! World-level deterministic state for Omniknight's Aghanim's Shard delayed Purification recast.
//! Contributes zero bytes to `World`'s state hash when empty.

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent pending Shard Purification recasts (bounded DoS cap).
pub const MAX_PENDING_PURIFICATIONS: usize = 16;

/// Delayed Aghanim's Shard Purification recast waiting for its `fire_tick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingPurification {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub heal: i32,
    pub radius: i32,
    pub damage_amp_bp: i32,
    pub fire_tick: u32,
}

state_hash!(PendingPurification {
    caster,
    target,
    level,
    heal,
    radius,
    damage_amp_bp,
    fire_tick
});

/// World-level deterministic runtime state for Omniknight.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OmniknightState {
    pub pending_purifications: Vec<PendingPurification>,
}

impl StateHash for OmniknightState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.pending_purifications.is_empty() {
            return;
        }
        fnv.u8(0xc7);
        self.pending_purifications.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for OmniknightState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            pending_purifications: vec![PendingPurification {
                caster: Entity::low(),
                target: Entity::high(),
                level: 3,
                heal: 195,
                radius: 260,
                damage_amp_bp: 10_000,
                fire_tick: 90,
            }],
        }
    }
}
