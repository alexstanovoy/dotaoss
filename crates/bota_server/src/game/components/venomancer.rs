//! World-level deterministic state for Venomancer's Venomous Gale waves and Noxious Plague hosts.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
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
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(VenomousGaleWave {
    owner,
    team,
    level,
    pos,
    dir,
    speed_per_tick,
    distance_left,
    radius,
    strike_damage,
    tick_damage,
    tick_interval,
    slow_pct,
    duration,
    create_wards,
    damage_amp_bp,
    hit
});

/// Active Noxious Plague infection on a primary or spread host.
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(NoxiousPlagueHost {
    owner,
    team,
    victim,
    is_hero,
    last_pos,
    level,
    dps_pct,
    tick_interval,
    next_tick_in,
    remaining_ticks,
    duration,
    radius,
    slow_pct,
    mres_reduce,
    spreads_left,
    spread_impact_damage,
    damage_amp_bp,
    infected
});

/// Active Venomous Gale decaying-slow tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GaleSlowTrack {
    pub victim: Entity,
    pub initial_slow: i16,
    pub total_ticks: u32,
}

state_hash!(GaleSlowTrack {
    victim,
    initial_slow,
    total_ticks
});

/// Match-scoped Venomancer runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VenomancerState {
    pub gales: Vec<VenomousGaleWave>,
    pub plagues: Vec<NoxiousPlagueHost>,
    pub gale_slows: Vec<GaleSlowTrack>,
}

impl StateHash for VenomancerState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.gales.is_empty() && self.plagues.is_empty() && self.gale_slows.is_empty() {
            return;
        }
        fnv.u8(0xa2);
        self.gales.state_hash(fnv);
        self.plagues.state_hash(fnv);
        self.gale_slows.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for VenomancerState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            gales: vec![VenomousGaleWave {
                owner: Entity::low(),
                team: Team::Radiant,
                level: 3,
                pos: Vec2::ZERO,
                dir: Vec2 {
                    x: Fixed::ONE,
                    y: Fixed::ZERO,
                },
                speed_per_tick: Fixed::from_int(40),
                distance_left: Fixed::from_int(800),
                radius: 125,
                strike_damage: 100,
                tick_damage: 100,
                tick_interval: 90,
                slow_pct: -50,
                duration: 450,
                create_wards: 2,
                damage_amp_bp: 10_000,
                hit: vec![Entity::high()],
            }],
            plagues: vec![NoxiousPlagueHost {
                owner: Entity::low(),
                team: Team::Radiant,
                victim: Entity::high(),
                is_hero: true,
                last_pos: Vec2::ZERO,
                level: 2,
                dps_pct: 4,
                tick_interval: 8,
                next_tick_in: 8,
                remaining_ticks: 120,
                duration: 120,
                radius: 700,
                slow_pct: 50,
                mres_reduce: 20,
                spreads_left: 2,
                spread_impact_damage: 250,
                damage_amp_bp: 10_000,
                infected: vec![Entity::high()],
            }],
            gale_slows: vec![GaleSlowTrack {
                victim: Entity::high(),
                initial_slow: -50,
                total_ticks: 450,
            }],
        }
    }
}
