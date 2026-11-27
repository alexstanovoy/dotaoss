//! World-level deterministic state for Venomancer's Venomous Gale waves and Noxious Plague hosts.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum active Plague Wards per owner (bounded DoS cap).
pub const MAX_PLAGUE_WARDS_PER_OWNER: usize = 24;

/// Maximum concurrent Venomous Gale waves in flight.
pub const MAX_VENOMOUS_GALES: usize = 16;

/// Maximum entities recorded as hit per Venomous Gale wave.
pub const MAX_GALE_HITS: usize = 64;

/// Maximum concurrent Noxious Plague hosts across a match.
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
    pub damage_amp_bp: i32,
    pub hit: Vec<Entity>,
}

/// Active Noxious Plague infection on a primary or spread host.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct NoxiousPlagueHost {
    pub owner: Entity,
    pub team: Team,
    pub victim: Entity,
    pub is_hero: bool,
    pub last_pos: Vec2,
    pub level: u8,
    pub dps_pct: u8,
    pub tick_interval: u16,
    pub next_tick_in: u16,
    pub remaining_ticks: u32,
    pub duration: u32,
    pub radius: i32,
    pub slow_pct: i16,
    pub mres_reduce: i16,
    pub spreads_left: u8,
    pub spread_impact_damage: i32,
    pub damage_amp_bp: i32,
    pub infected: Vec<Entity>,
}

/// Active Venomous Gale decaying-slow tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GaleSlowTrack {
    pub victim: Entity,
    pub initial_slow: i16,
    pub total_ticks: u32,
}

/// Match-scoped Venomancer runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xa2)]
pub struct VenomancerState {
    pub gales: Vec<VenomousGaleWave>,
    pub plagues: Vec<NoxiousPlagueHost>,
    pub gale_slows: Vec<GaleSlowTrack>,
}

impl VenomancerState {
    pub fn is_idle(&self) -> bool {
        let Self {
            gales,
            plagues,
            gale_slows,
        } = self;
        gales.is_empty() && plagues.is_empty() && gale_slows.is_empty()
    }
}
