//! World-level deterministic state for Dark Seer's Vacuum pulls, Surge Shard trails,
//! Normal Punch travel history/delayed illusions, and Wall of Replica walls.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent Vacuum pulls across a match.
pub const MAX_VACUUM_PULLS: usize = 64;

/// Maximum concurrent Surge Shard trail emitters across a match.
pub const MAX_SURGE_TRAILS: usize = 32;

/// Maximum concurrent Normal Punch travel trackers across a match.
pub const MAX_PUNCH_TRAILS: usize = 16;

/// Maximum samples retained per Normal Punch travel tracker (3.0s at 30 Hz).
pub const MAX_PUNCH_SAMPLES: usize = 96;

/// Maximum pending Normal Punch delayed illusion spawns.
pub const MAX_PENDING_PUNCH_ILLUSIONS: usize = 16;

/// Maximum active Walls of Replica across a match.
pub const MAX_WALLS: usize = 8;

/// Maximum active Walls of Replica per owner.
pub const MAX_WALLS_PER_OWNER: usize = 2;

/// Hard cap on living Dark Seer illusions (Wall of Replica + Normal Punch) per owner.
pub const MAX_DARK_SEER_ILLUSIONS_PER_OWNER: usize = 8;

/// Active Vacuum pull moving `victim` toward `center`, dealing damage on completion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct VacuumPull {
    pub owner: Entity,
    pub victim: Entity,
    pub center: Vec2,
    pub remaining_ticks: u16,
    pub damage: i32,
    pub damage_amp_bp: i32,
}

/// Active Aghanim's Shard Surge trail emitter following `unit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SurgeTrail {
    pub owner: Entity,
    pub team: Team,
    pub unit: Entity,
    pub last_pos: Vec2,
    pub dist_accum: Fixed,
    pub trail_radius: i32,
    pub trail_duration: u32,
    pub trail_slow_pct: i16,
    pub trail_pulse_dmg: i32,
    pub trail_interval: u16,
    pub damage_amp_bp: i32,
    pub remaining_ticks: u16,
}

/// One per-tick movement sample for Normal Punch distance charging (sub-unit `Fixed` precision).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PunchSample {
    pub tick: u32,
    pub dist: Fixed,
}

/// Recent travel distance tracker for a unit holding Normal Punch.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PunchTrail {
    pub unit: Entity,
    pub last_pos: Vec2,
    pub samples: Vec<PunchSample>,
}

/// Delayed illusion spawn triggered by Normal Punch (`normal_punch_illusion_delay = 0.25s`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingPunchIllusion {
    pub owner: Entity,
    pub victim: Entity,
    pub spawn_pos: Vec2,
    pub delay_ticks: u16,
    pub illusion_duration: u32,
    pub dealt_bp: i32,
    pub taken_bp: i32,
}

/// Active Wall of Replica segment spawning illusions of crossing enemy heroes.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ReplicaWall {
    pub owner: Entity,
    pub team: Team,
    pub start: Vec2,
    pub end: Vec2,
    pub remaining_ticks: u32,
    pub dealt_bp: i32,
    pub taken_bp: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub wall_damage: i32,
    pub damage_amp_bp: i32,
    pub replicas: Vec<(Entity, Entity)>,
}

/// Match-scoped Dark Seer runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xf6)]
pub struct DarkSeerState {
    pub pulls: Vec<VacuumPull>,
    pub surge_trails: Vec<SurgeTrail>,
    pub punch_trails: Vec<PunchTrail>,
    pub pending_illusions: Vec<PendingPunchIllusion>,
    pub walls: Vec<ReplicaWall>,
    pub owned_illusions: Vec<(Entity, Entity)>,
}

impl DarkSeerState {
    pub fn is_idle(&self) -> bool {
        let Self {
            pulls,
            surge_trails,
            punch_trails,
            pending_illusions,
            walls,
            owned_illusions,
        } = self;
        pulls.is_empty()
            && surge_trails.is_empty()
            && punch_trails.is_empty()
            && pending_illusions.is_empty()
            && walls.is_empty()
            && owned_illusions.is_empty()
    }
}
