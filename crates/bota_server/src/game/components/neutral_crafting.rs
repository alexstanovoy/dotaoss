//! Per-match and per-seat state for Dota 7.42 neutral item crafting and the dedicated neutral
//! slot.

use bota_core::NeutralOffer;

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::ItemStack;

/// Tag under which enabled neutral crafting state enters the world fingerprint.
const NEUTRAL_CRAFTING_HASH_TAG: u8 = 0xB9;

/// The crafted neutral item sitting in a hero's dedicated neutral slot: its artifact, its
/// enchantment, and the 1-based tier at which it was crafted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralSlot {
    pub artifact: ItemStack,
    pub enchantment: ItemStack,
    pub tier: u8,
}

state_hash!(NeutralSlot {
    artifact,
    enchantment,
    tier
});

/// One seat's Madstone balance, tier progression, and current offer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NeutralCraftingSeat {
    pub madstone: u16,
    /// Highest tier crafted (`0` = none yet, `1..=4`).
    pub crafted_tier: u8,
    /// Completed top-tier recrafts (`0` on first Tier 4 craft).
    pub recrafts: u16,
    /// Materialized deterministic offer for the next unlocked tier, if any.
    pub offer: Option<NeutralOffer>,
}

impl StateHash for NeutralCraftingSeat {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.madstone.state_hash(fnv);
        self.crafted_tier.state_hash(fnv);
        self.recrafts.state_hash(fnv);
        match self.offer {
            None => fnv.u8(0),
            Some(offer) => {
                fnv.u8(1);
                offer.tier.state_hash(fnv);
                offer.artifact_count.state_hash(fnv);
                for item in offer.artifacts() {
                    item.0.state_hash(fnv);
                }
                offer.enchantment_count.state_hash(fnv);
                for ench in offer.enchantments() {
                    ench.item.0.state_hash(fnv);
                    ench.level.state_hash(fnv);
                }
            }
        }
    }
}

/// Match-wide neutral crafting toggle and per-seat state.
///
/// When disabled (`enabled == false` and `seats` empty), contributes zero bytes to
/// [`World::state_hash`](crate::game::World::hash) so knob-OFF match fingerprints are unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NeutralCraftingWorld {
    pub enabled: bool,
    pub seats: Vec<NeutralCraftingSeat>,
}

impl StateHash for NeutralCraftingWorld {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.enabled && self.seats.is_empty() {
            return;
        }
        fnv.u8(NEUTRAL_CRAFTING_HASH_TAG);
        self.enabled.state_hash(fnv);
        self.seats.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for NeutralCraftingWorld {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let mut offer = NeutralOffer::EMPTY;
        offer.tier = 1;
        offer.artifacts[0] = bota_proto::ItemId(164);
        offer.artifact_count = 1;
        offer.enchantments[0] = bota_proto::NeutralEnchantmentView {
            item: bota_proto::ItemId(176),
            level: 1,
        };
        offer.enchantment_count = 1;
        Self {
            enabled: true,
            seats: vec![NeutralCraftingSeat {
                madstone: 6,
                crafted_tier: 1,
                recrafts: 2,
                offer: Some(offer),
            }],
        }
    }
}
