//! World-level deterministic state for Slardar's Water Puddles, Corrosive Haze puddle trails,
//! and Guardian Sprint 2.5s slow-immunity burst windows. Contributes zero bytes to `World`'s
//! state hash when empty.

use bota_proto::{Fixed, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Water Puddles across a match (bounded DoS cap).
pub const MAX_SLARDAR_PUDDLES: usize = 32;

/// Maximum concurrent Corrosive Haze puddle trail trackers across a match (bounded DoS cap).
pub const MAX_HAZE_TRAILS: usize = 16;

/// Maximum concurrent Guardian Sprint burst trackers across a match (bounded DoS cap).
pub const MAX_SPRINT_BURSTS: usize = 16;

/// Temporary Water Puddle created by Slithereen Crush or Corrosive Haze's trail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaterPuddle {
    pub owner: Entity,
    pub center: Vec2,
    pub radius: Fixed,
    pub remaining_ticks: u32,
}

state_hash!(WaterPuddle {
    owner,
    center,
    radius,
    remaining_ticks
});

/// Tracks a Corrosive Haze target so it leaves temporary Water Puddles as it moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HazeTrail {
    pub caster: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub puddle_radius: Fixed,
    pub puddle_ticks: u32,
}

state_hash!(HazeTrail {
    caster,
    target,
    last_pos,
    puddle_radius,
    puddle_ticks
});

/// Tracks the initial 2.5s unslowable speed-burst phase of Guardian Sprint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SprintBurst {
    pub unit: Entity,
    pub remaining_ticks: u16,
}

state_hash!(SprintBurst {
    unit,
    remaining_ticks
});

/// Match-scoped Slardar runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlardarState {
    pub puddles: Vec<WaterPuddle>,
    pub haze_trails: Vec<HazeTrail>,
    pub sprint_bursts: Vec<SprintBurst>,
}

impl StateHash for SlardarState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.puddles.is_empty() && self.haze_trails.is_empty() && self.sprint_bursts.is_empty() {
            return;
        }
        fnv.u8(0xfb);
        self.puddles.state_hash(fnv);
        self.haze_trails.state_hash(fnv);
        self.sprint_bursts.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for SlardarState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            puddles: vec![WaterPuddle {
                owner: Entity::low(),
                center: Vec2::ZERO,
                radius: Fixed::from_int(325),
                remaining_ticks: 210,
            }],
            haze_trails: vec![HazeTrail {
                caster: Entity::low(),
                target: Entity::high(),
                last_pos: Vec2::ZERO,
                puddle_radius: Fixed::from_int(100),
                puddle_ticks: 210,
            }],
            sprint_bursts: vec![SprintBurst {
                unit: Entity::low(),
                remaining_ticks: 75,
            }],
        }
    }
}
