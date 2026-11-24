//! World-level deterministic state for Abaddon's Aphotic Shield tracking.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::Team;

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent tracked Aphotic Shields (bounded DoS cap).
pub const MAX_APHOTIC_SHIELDS: usize = 32;

/// Metadata for an active Aphotic Shield barrier so depletion, expiry, or dispel
/// triggers its AoE Magical explosion (plus Aghanim's Shard absorbed-damage bonus).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

state_hash!(AphoticShieldTrack {
    unit,
    caster,
    team,
    initial_absorb,
    absorbed,
    radius,
    absorb_to_damage_pct,
    absorb_damage_aoe,
    damage_amp_bp
});

/// World-level Abaddon runtime state. Hashes zero bytes when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AbaddonState {
    pub shields: Vec<AphoticShieldTrack>,
}

impl StateHash for AbaddonState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.shields.is_empty() {
            fnv.u8(0xAB);
            self.shields.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for AbaddonState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            shields: vec![AphoticShieldTrack {
                unit: Entity::low(),
                caster: Entity::high(),
                team: Team::Radiant,
                initial_absorb: 210,
                absorbed: 50,
                radius: 675,
                absorb_to_damage_pct: 75,
                absorb_damage_aoe: 675,
                damage_amp_bp: 10_000,
            }],
        }
    }
}
