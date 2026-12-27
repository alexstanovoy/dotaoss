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

/// Match-scoped Phantom Assassin runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x5D)]
pub struct PhantomAssassinState {
    pub rings: Vec<FanOfKnivesRing>,
}
