//! World-level deterministic state for Centaur Warrunner's Hoof Stomp wind-ups,
//! Stampede trample trackers, and Work Horse / Hitch a Ride cart passengers.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent Hoof Stomp wind-ups (bounded DoS cap).
pub const MAX_HOOF_STOMPS: usize = 16;

/// Maximum concurrent Stampede trample trackers (bounded DoS cap).
pub const MAX_STAMPEDES: usize = 16;

/// Maximum concurrent Work Horse / Hitch a Ride cart passengers (bounded DoS cap).
pub const MAX_CENTAUR_CARTS: usize = 16;

/// Active Hoof Stomp wind-up allowing movement before detonation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HoofStompWindup {
    pub owner: Entity,
    pub team: Team,
    pub remaining_ticks: u16,
    pub radius: i32,
    pub damage: i32,
    pub stun_ticks: u32,
    pub damage_amp_bp: i32,
    pub mana_cost: i32,
}

/// Active Stampede (or Work Horse self-Stampede) trample tracker.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StampedeActive {
    pub owner: Entity,
    pub team: Team,
    pub remaining_ticks: u32,
    pub radius: i32,
    pub damage: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub damage_amp_bp: i32,
    pub self_only: bool,
    pub trampled: Vec<Entity>,
}

/// Allied hero riding inside Centaur's Hitch a Ride cart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CentaurCart {
    pub driver: Entity,
    pub passenger: Entity,
    pub remaining_ticks: u32,
    pub break_distance: Fixed,
    pub last_driver_pos: Vec2,
}

/// Match-scoped Centaur Warrunner runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xf9)]
pub struct CentaurState {
    pub stomps: Vec<HoofStompWindup>,
    pub stampedes: Vec<StampedeActive>,
    pub carts: Vec<CentaurCart>,
}

impl CentaurState {
    pub fn is_idle(&self) -> bool {
        let Self {
            stomps,
            stampedes,
            carts,
        } = self;
        stomps.is_empty() && stampedes.is_empty() && carts.is_empty()
    }
}
