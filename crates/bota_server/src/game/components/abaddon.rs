//! World-level deterministic state for Abaddon's Aphotic Shield tracking.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::Team;

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent tracked Aphotic Shields (bounded DoS cap).
pub const MAX_APHOTIC_SHIELDS: usize = 32;

/// Metadata for an active Aphotic Shield barrier so depletion, expiry, or dispel
/// triggers its AoE Magical explosion (plus Aghanim's Shard absorbed-damage bonus).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AphoticShieldTrack {
    pub unit: Entity,
    pub caster: Entity,
    pub team: Team,
    pub initial_absorb: i32,
    pub absorbed: i32,
    pub radius: i32,
    pub absorb_to_damage_pct: u16,
    pub absorb_damage_aoe: i32,
    pub damage_amp_bp: i32,
}

/// World-level Abaddon runtime state. Hashes zero bytes when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xAB)]
pub struct AbaddonState {
    pub shields: Vec<AphoticShieldTrack>,
}

impl AbaddonState {
    pub fn is_idle(&self) -> bool {
        let Self { shields } = self;
        shields.is_empty()
    }
}
