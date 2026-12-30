//! Marci (`npc_dota_hero_marci`):
//! - Q — Dispose (`marci_grapple`)
//! - W — Rebound (`marci_companion_run`)
//! - E — Bodyguard (`marci_bodyguard`)
//! - Innate — Special Delivery (`marci_special_delivery`)
//! - R — Unleash (`marci_unleash`)

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World};

pub const MAX_MARCI_RECORDS: usize = 16;

/// Whether `effect` is Marci's Unleash Flurry charge buff (constant attack speed per flurry).
pub fn is_marci_unleash_flurry(effect: dotaoss_proto::EffectId) -> bool {
    effect == dotaoss_proto::EffectId::MARCI_UNLEASH_FLURRY
}

/// Active Unleash Fury combo tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct UnleashState {
    pub unit: Entity,
    pub level: u8,
    pub charges_left: u8,
    pub last_hit_tick: u32,
    pub cd_until: u32,
    /// The seats, a bit each, whose heroes this Unleash has struck.
    pub struck: u32,
}

/// Match-scoped Marci runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x35)]
pub struct MarciState {
    pub unleashes: Vec<UnleashState>,
}

impl World {
    pub fn unleash_recovering(&self, unit: Entity) -> bool {
        self.marci
            .unleashes
            .iter()
            .any(|state| state.unit == unit && state.cd_until > self.tick)
    }

    pub fn marci_attack_gain(&self, unit: Entity, speed: dotaoss_proto::Fixed) -> Option<u32> {
        if self.has_effect(unit, dotaoss_proto::EffectId::MARCI_UNLEASH_FLURRY) {
            return Some(dotaoss_core::attack_gain_uncapped(speed));
        }
        if !self.unleash_recovering(unit) {
            return None;
        }
        let bat_ms = self.stats.get(unit).map_or(0, |s| s.attack_time);
        let fixed_ms = dotaoss_core::heroes::marci::data::MARCI_UNLEASH_V
            .recovery_fixed_attack_rate
            .first()
            .secs()
            .0;
        if bat_ms > 0 && fixed_ms > 0 {
            let effective = dotaoss_proto::Fixed::from_ratio(
                (bat_ms as i32).saturating_mul(dotaoss_core::rules::BASE_ATTACK_SPEED),
                fixed_ms as i32,
            );
            Some(dotaoss_core::attack_gain_uncapped(effective))
        } else {
            None
        }
    }
}
