//! World-level deterministic state for Lina's delayed Light Strike Array and Laguna Blade.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent pending Light Strike Array strikes (bounded DoS cap).
pub const MAX_PENDING_LSA: usize = 16;

/// Maximum concurrent pending Laguna Blade strikes (bounded DoS cap).
pub const MAX_PENDING_LAGUNA: usize = 16;

/// Delayed Light Strike Array detonation waiting for its `fire_tick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingLsa {
    pub caster: Entity,
    pub team: Team,
    pub level: u8,
    pub center: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub stun_ticks: u32,
    pub damage_amp_bp: i32,
    pub fire_tick: u32,
}

/// Delayed Laguna Blade impact waiting for its `fire_tick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingLaguna {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub fire_tick: u32,
}

/// World-level deterministic runtime state for Lina.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xc6)]
pub struct LinaState {
    pub pending_lsa: Vec<PendingLsa>,
    pub pending_laguna: Vec<PendingLaguna>,
}

impl LinaState {
    pub fn is_idle(&self) -> bool {
        let Self {
            pending_lsa,
            pending_laguna,
        } = self;
        pending_lsa.is_empty() && pending_laguna.is_empty()
    }
}
