//! World-level deterministic state for Centaur Warrunner's Hoof Stomp wind-ups,
//! Stampede trample trackers, and Work Horse / Hitch a Ride cart passengers.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Hoof Stomp wind-ups (bounded DoS cap).
pub const MAX_HOOF_STOMPS: usize = 16;

/// Maximum concurrent Stampede trample trackers (bounded DoS cap).
pub const MAX_STAMPEDES: usize = 16;

/// Maximum concurrent Work Horse / Hitch a Ride cart passengers (bounded DoS cap).
pub const MAX_CENTAUR_CARTS: usize = 16;

/// Active Hoof Stomp wind-up allowing movement before detonation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoofStompWindup {
    pub owner: Entity,
    pub team: Team,
    pub remaining_ticks: u16,
    pub radius: i32,
    pub damage: i32,
    pub stun_ticks: u32,
    pub damage_amp_bp: i32,
}

state_hash!(HoofStompWindup {
    owner,
    team,
    remaining_ticks,
    radius,
    damage,
    stun_ticks,
    damage_amp_bp
});

/// Active Stampede (or Work Horse self-Stampede) trample tracker.
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(StampedeActive {
    owner,
    team,
    remaining_ticks,
    radius,
    damage,
    slow_pct,
    slow_ticks,
    damage_amp_bp,
    self_only,
    trampled
});

/// Allied hero riding inside Centaur's Hitch a Ride cart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CentaurCart {
    pub driver: Entity,
    pub passenger: Entity,
    pub remaining_ticks: u32,
    pub break_distance: Fixed,
    pub last_driver_pos: Vec2,
}

state_hash!(CentaurCart {
    driver,
    passenger,
    remaining_ticks,
    break_distance,
    last_driver_pos
});

/// Match-scoped Centaur Warrunner runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CentaurState {
    pub stomps: Vec<HoofStompWindup>,
    pub stampedes: Vec<StampedeActive>,
    pub carts: Vec<CentaurCart>,
}

impl StateHash for CentaurState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.stomps.is_empty() && self.stampedes.is_empty() && self.carts.is_empty() {
            return;
        }
        fnv.u8(0xf9);
        self.stomps.state_hash(fnv);
        self.stampedes.state_hash(fnv);
        self.carts.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for CentaurState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            stomps: vec![HoofStompWindup {
                owner: Entity::low(),
                team: Team::Radiant,
                remaining_ticks: 15,
                radius: 325,
                damage: 70,
                stun_ticks: 48,
                damage_amp_bp: 10_000,
            }],
            stampedes: vec![StampedeActive {
                owner: Entity::low(),
                team: Team::Radiant,
                remaining_ticks: 105,
                radius: 105,
                damage: 100,
                slow_pct: 100,
                slow_ticks: 90,
                damage_amp_bp: 10_000,
                self_only: false,
                trampled: vec![Entity::high()],
            }],
            carts: vec![CentaurCart {
                driver: Entity::low(),
                passenger: Entity::high(),
                remaining_ticks: 240,
                break_distance: Fixed::from_int(600),
                last_driver_pos: Vec2::ZERO,
            }],
        }
    }
}
