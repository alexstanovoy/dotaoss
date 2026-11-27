//! World-level deterministic state for Bounty Hunter's Shuriken Toss bounces and Shadow Walk fade.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent Shuriken Toss projectiles in flight.
pub const MAX_SHURIKENS: usize = 32;

/// Maximum Track bounces per Shuriken Toss cast.
pub const MAX_SHURIKEN_BOUNCES: u8 = 16;

/// Maximum concurrent Shadow Walk fade/active states across a match.
pub const MAX_WIND_WALKS: usize = 32;

/// In-flight Shuriken Toss projectile (primary or Track bounce).
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShurikenFlight {
    pub owner: Entity,
    pub team: Team,
    pub target: Entity,
    pub pos: Vec2,
    pub last_pos: Vec2,
    pub speed_per_tick: Fixed,
    pub level: u8,
    pub damage: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub bounce_aoe: i32,
    pub scepter_jinada: bool,
    pub damage_amp_bp: i32,
    pub blockable: bool,
    pub reflected: bool,
    pub bounces_left: u8,
    pub hit: Vec<Entity>,
}

/// Active Shadow Walk / Friendly Shadow fade and invisibility-break stun state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WindWalkState {
    pub unit: Entity,
    pub caster: Entity,
    pub fade_left: u16,
    pub faded: bool,
    pub move_speed_pct: i16,
    pub damage_reduction_pct: i16,
    pub stun_ticks: u32,
}

/// Match-scoped Bounty Hunter runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xa3)]
pub struct BountyHunterState {
    pub shurikens: Vec<ShurikenFlight>,
    pub wind_walks: Vec<WindWalkState>,
}

impl BountyHunterState {
    pub fn is_idle(&self) -> bool {
        let Self {
            shurikens,
            wind_walks,
        } = self;
        shurikens.is_empty() && wind_walks.is_empty()
    }
}
