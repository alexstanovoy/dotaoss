//! World-level deterministic state for Venomancer's Gale waves and contagious Plague markers.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum active Plague Wards per owner (bounded DoS cap).
pub const MAX_PLAGUE_WARDS_PER_OWNER: usize = 24;

/// Maximum concurrent Venomous Gale waves in flight.
pub const MAX_VENOMOUS_GALES: usize = 16;

/// Maximum entities recorded as hit per Venomous Gale wave.
pub const MAX_GALE_HITS: usize = 64;

/// Maximum concurrent Noxious Plague hosts across a match, and Plagues flying to a next one.
pub const MAX_NOXIOUS_PLAGUES: usize = 32;

/// In-flight linear Venomous Gale wave.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct VenomousGaleWave {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub pos: Vec2,
    pub dir: Vec2,
    pub speed_per_tick: Fixed,
    pub distance_left: Fixed,
    pub radius: i32,
    pub strike_damage: i32,
    pub tick_damage: i32,
    pub tick_interval: u16,
    pub slow_pct: i16,
    pub duration: u32,
    pub create_wards: u8,
    pub hit: Vec<Entity>,
}

/// A contagious marker's spread parameters, kept until the marker is removed.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PlagueSpread {
    pub owner: Entity,
    pub victim: Entity,
    pub duration: u32,
    pub radius: i32,
    pub spreads_left: u8,
    pub impact_damage: i32,
    pub dot: dotaoss_core::DeltaModifier,
    /// What the cast that brought it was a copy of, if of any: it spreads at that strength.
    pub origin: crate::game::CastOrigin,
    pub infected: Vec<Entity>,
}

/// A Plague on its way from the host it has left to its next victim.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PlagueFlight {
    pub missile: Entity,
    /// Whether it strikes as it lands, as one out of a hero does.
    pub strikes: bool,
    pub plague: PlagueSpread,
}

/// Match-scoped Venomancer runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xa2)]
pub struct VenomancerState {
    pub gales: Vec<VenomousGaleWave>,
    pub plagues: Vec<PlagueSpread>,
    pub flights: Vec<PlagueFlight>,
}

impl VenomancerState {
    pub fn is_idle(&self) -> bool {
        self.gales.is_empty() && self.plagues.is_empty() && self.flights.is_empty()
    }
}
