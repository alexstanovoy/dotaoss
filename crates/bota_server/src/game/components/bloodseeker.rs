//! World-level deterministic state for Bloodseeker's Blood Rite delays, Rupture movement
//! trackers, and Thirst kill-linger timers. Contributes zero bytes to `World`'s state hash
//! when empty.

use bota_proto::{Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent pending Blood Rite circles across a match (bounded DoS cap).
pub const MAX_BLOOD_RITES: usize = 16;

/// Maximum concurrent Rupture movement trackers across a match (bounded DoS cap).
pub const MAX_RUPTURES: usize = 16;

/// Maximum concurrent Thirst post-kill linger entries across a match (bounded DoS cap).
pub const MAX_THIRST_LINGERS: usize = 32;

/// Pending Blood Rite ground circle awaiting its 2.6s detonation delay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BloodRite {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub silence_ticks: u32,
    pub damage_amp_bp: i32,
    pub remaining_ticks: u32,
}

/// Active Rupture movement tracker for a single ruptured target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RuptureTrack {
    pub caster: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub move_dmg_pct: u16,
    pub damage_amp_bp: i32,
    pub accum_milli: i32,
    pub beat_in: u8,
}

/// Lingering Thirst movement speed bonus after an enemy hero dies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ThirstLinger {
    pub owner: Entity,
    pub bonus_pct: u16,
    pub remaining_ticks: u32,
}

/// Match-scoped Bloodseeker runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xfa)]
pub struct BloodseekerState {
    pub rites: Vec<BloodRite>,
    pub ruptures: Vec<RuptureTrack>,
    pub thirst_lingers: Vec<ThirstLinger>,
}

impl BloodseekerState {
    pub fn is_idle(&self) -> bool {
        let Self {
            rites,
            ruptures,
            thirst_lingers,
        } = self;
        rites.is_empty() && ruptures.is_empty() && thirst_lingers.is_empty()
    }
}
