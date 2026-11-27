//! World-level deterministic state for Riki's Smoke Screen clouds and active
//! Tricks of the Trade channels. Emits zero bytes to `StateHash` when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent Smoke Screen clouds across a match (bounded DoS cap).
pub const MAX_SMOKE_CLOUDS: usize = 64;

/// An active Smoke Screen ground cloud (`riki_smoke_screen`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SmokeCloud {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub radius: Fixed,
    pub miss_pct: u8,
    pub armor_reduction: u8,
    pub block_targeting: bool,
    pub ticks_left: u16,
}

/// An active Tricks of the Trade channel (`riki_tricks_of_the_trade`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TricksChannel {
    pub caster: Entity,
    pub team: Team,
    pub center: Vec2,
    pub ally: Option<Entity>,
    pub radius: Fixed,
    pub attacks_left: u8,
    pub interval_ticks: u16,
    pub next_attack_tick: u32,
    pub fixed_damage: i32,
    pub base_dmg_pct: i32,
}

/// Match-scoped Riki runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Riki preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
pub struct RikiState {
    #[state_hash(ext = 0xda)]
    pub tricks: Vec<TricksChannel>,
}

impl RikiState {
    pub fn is_idle(&self) -> bool {
        let Self { tricks } = self;
        tricks.is_empty()
    }
}
