//! World-level deterministic state for Witch Doctor's active Death Wards and pending
//! Paralyzing Cask bounces. Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Team, Vec2};

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{Entity, TrackingPayload};

/// Maximum concurrent Death Wards across a match (bounded DoS cap).
pub const MAX_DEATH_WARDS: usize = 64;
/// Maximum pending Paralyzing Cask bounces across a match (bounded DoS cap).
pub const MAX_CASK_BOUNCES: usize = 64;

/// An active invulnerable Death Ward (from Death Ward channel or Voodoo Switcheroo).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeathWard {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub damage: i32,
    pub range: i32,
    /// Attack interval in `1/3 ms` units (`660` = 220ms base, `1200` = 400ms Switcheroo).
    pub interval_third_ms: u16,
    /// Accumulated `1/3 ms` units (`+100` per tick = `33.333... ms`).
    pub accum_third_ms: u16,
    /// Remaining lifetime in ticks.
    pub ticks_left: u16,
    /// `true` when spawned by Voodoo Switcheroo (tied to Switcheroo buff, not Death Ward channel).
    pub from_switcheroo: bool,
    /// Scepter bounce radius (`0` without Scepter).
    pub scepter_bounce_radius: i32,
    /// Scepter lifesteal percent (`0` without Scepter).
    pub scepter_lifesteal_pct: u8,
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

/// Match-scoped Witch Doctor runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Witch Doctor preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct WitchDoctorState {
    pub death_wards: Vec<DeathWard>,
    pub cask_bounces: Vec<CaskBounce>,
}

impl WitchDoctorState {
    pub fn is_idle(&self) -> bool {
        let Self {
            death_wards,
            cask_bounces,
        } = self;
        death_wards.is_empty() && cask_bounces.is_empty()
    }
}

impl StateHash for WitchDoctorState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.death_wards.is_empty() {
            fnv.u8(0xbc);
            self.death_wards.state_hash(fnv);
        }
        if !self.cask_bounces.is_empty() {
            fnv.u8(0xbd);
            self.cask_bounces.state_hash(fnv);
        }
    }
}
