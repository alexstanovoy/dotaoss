//! World-level deterministic state for Bloodseeker's Blood Rite delays and Rupture movement
//! trackers. Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{CastOrigin, Entity};

/// Maximum concurrent pending Blood Rite circles across a match (bounded DoS cap).
pub const MAX_BLOOD_RITES: usize = 16;

/// Maximum concurrent Rupture movement trackers across a match (bounded DoS cap).
pub const MAX_RUPTURES: usize = 16;

/// Pending Blood Rite ground circle awaiting its 2.6s detonation delay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BloodRite {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub silence_ticks: u32,
    pub remaining_ticks: u32,
}

/// Active Rupture movement tracker for a single ruptured target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RuptureTrack {
    pub caster: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub move_dmg_pct: u16,
    pub origin: CastOrigin,
    pub accum_milli: i32,
    pub beat_in: u8,
}

/// Match-scoped Bloodseeker runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xfa)]
pub struct BloodseekerState {
    pub ruptures: Vec<RuptureTrack>,
}

impl BloodseekerState {
    pub fn is_idle(&self) -> bool {
        let Self { ruptures } = self;
        ruptures.is_empty()
    }
}
