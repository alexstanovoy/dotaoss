//! World-level deterministic state for Witch Doctor's active Death Wards and pending
//! Paralyzing Cask bounces. Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, TrackingPayload};

/// Maximum pending Paralyzing Cask bounces across a match.
pub const MAX_CASK_BOUNCES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeathWardAttack {
    pub caster: Entity,
    pub damage: i32,
    pub range: i32,
    pub interval_third_ms: u16,
    pub accumulated_third_ms: u16,
    pub bounce_radius: i32,
}

/// A delayed Paralyzing Cask bounce waiting its `0.1s` (`3` tick) bounce delay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CaskBounce {
    pub owner: Entity,
    pub team: Team,
    pub from_target: Entity,
    pub pos: Vec2,
    pub wait_ticks: u8,
    pub payload: TrackingPayload,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0xbd)]
pub struct WitchDoctorState {
    pub cask_bounces: Vec<CaskBounce>,
}

impl WitchDoctorState {
    pub fn is_idle(&self) -> bool {
        self.cask_bounces.is_empty()
    }
}
