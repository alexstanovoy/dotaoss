//! Phantom Assassin: Stifling Dagger, Phantom Strike, Immaterial, Coup de Grace, Blur, and Fan of Knives.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::IdleState;

pub const MAX_FAN_OF_KNIVES_RINGS: usize = 16;
pub const MAX_FAN_OF_KNIVES_HITS: usize = 64;

/// Active expanding Fan of Knives ring emitted from Phantom Assassin's cast position.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FanOfKnivesRing {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: Fixed,
    pub max_radius: Fixed,
    pub speed_per_tick: Fixed,
    pub pct_health_damage: i32,
    pub max_damage: i32,
    pub duration: u32,
    pub hit: Vec<Entity>,
}

/// Pending Stifling Dagger slow deferred until after the attack blow resolves (so Aeon Disk's
/// dispel on the dagger's damage runs before the slow is laid).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingDaggerSlow {
    pub owner: Entity,
    pub target: Entity,
    pub lvl: u8,
}

/// Match-scoped Phantom Assassin runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x5D)]
pub struct PhantomAssassinState {
    pub rings: Vec<FanOfKnivesRing>,
    pub pending_slows: Vec<PendingDaggerSlow>,
}
