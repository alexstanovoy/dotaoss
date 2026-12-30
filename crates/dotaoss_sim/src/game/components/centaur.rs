//! World-level deterministic state for Centaur Warrunner's Hoof Stomp wind-ups,
//! Stampede trample trackers, and Work Horse / Hitch a Ride cart passengers.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState};

/// Maximum concurrent Hoof Stomp wind-ups (bounded DoS cap).
pub const MAX_HOOF_STOMPS: usize = 16;

/// Maximum concurrent Stampede trample trackers (bounded DoS cap).
pub const MAX_STAMPEDES: usize = 16;

/// Maximum concurrent Work Horse / Hitch a Ride cart passengers (bounded DoS cap).
pub const MAX_CENTAUR_CARTS: usize = 16;

/// Maximum concurrent lingering L25L Retaliate Aura records (bounded DoS cap).
pub const MAX_RETALIATE_AURAS: usize = 32;

/// Lingering L25L Retaliate Aura record on an allied hero (0.50 s aura linger).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RetaliateAura {
    pub ally: Entity,
    pub holder: Entity,
    pub expires_at: u32,
}

/// Active Hoof Stomp wind-up allowing movement before detonation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HoofStompWindup {
    pub owner: Entity,
    pub team: Team,
    /// Where it lands: under its owner, or where its owner fell.
    pub at: Vec2,
    pub remaining_ticks: u16,
    pub radius: i32,
    pub damage: i32,
    pub stun_ticks: u32,
    pub mana_cost: i32,
}

/// Active Stampede trample tracker.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StampedeActive {
    pub owner: Entity,
    pub team: Team,
    pub remaining_ticks: u32,
    pub radius: i32,
    pub damage: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub trampled: Vec<Entity>,
}

/// Allied hero riding inside Centaur's Hitch a Ride cart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CentaurCart {
    pub driver: Entity,
    pub passenger: Entity,
    pub remaining_ticks: u32,
    pub break_distance: Fixed,
    /// Current 2D world position of the towed cart body (trails the driver on a tractrix tether).
    pub cart_pos: Vec2,
    /// Whether the passenger is still airborne in the 0.5 s Mount toss before seating.
    pub tossing: bool,
}

/// Match-scoped Centaur Warrunner runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0xf9)]
pub struct CentaurState {
    pub stomps: Vec<HoofStompWindup>,
    pub stampedes: Vec<StampedeActive>,
    pub carts: Vec<CentaurCart>,
    pub retaliate_auras: Vec<RetaliateAura>,
}
