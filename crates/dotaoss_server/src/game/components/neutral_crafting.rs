//! Per-match and per-seat state for Dota 7.42 neutral item crafting and the dedicated neutral
//! slot.

use dotaoss_core::NeutralOffer;

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::ItemStack;

/// Tag under which enabled neutral crafting state enters the world fingerprint.
const NEUTRAL_CRAFTING_HASH_TAG: u8 = 0xEB;

/// The crafted neutral item sitting in a hero's dedicated neutral slot: its artifact, its
/// enchantment, and the 1-based tier at which it was crafted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct NeutralSlot {
    pub artifact: ItemStack,
    pub enchantment: ItemStack,
    pub tier: u8,
}

/// Compact copy of the last [`dotaoss_proto::NeutralCraftingView`] emitted for one seat, used to
/// emit updates on change rather than every tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NeutralCraftingEmitted {
    pub madstone: u16,
    pub madstone_cap: Option<u16>,
    pub crafted_tier: u8,
    pub recrafts: u16,
    pub craft_cost: Option<u16>,
    pub offer: Option<NeutralOffer>,
    /// Whether the options of the offer were told: see [`dotaoss_core::neutral_offer_open`].
    pub open: bool,
}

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
    /// The tick of the seat's last craft. Any other craft order applied on that tick was sent
    /// before its sender could see the offer that craft put up, so it is refused.
    pub crafted_at: Option<u32>,
    /// Last wire events emitted for this seat (excluded from simulation state hash).
    pub emitted: Option<NeutralCraftingEmitted>,
}

impl StateHash for NeutralCraftingSeat {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.madstone.state_hash(fnv);
        self.crafted_tier.state_hash(fnv);
        self.recrafts.state_hash(fnv);
        match self.crafted_at {
            None => fnv.u8(0),
            Some(tick) => {
                fnv.u8(1);
                tick.state_hash(fnv);
            }
        }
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
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash)]
#[state_hash(ext = NEUTRAL_CRAFTING_HASH_TAG)]
pub struct NeutralCraftingWorld {
    pub enabled: bool,
    pub seats: Vec<NeutralCraftingSeat>,
}

#[cfg(test)]
impl crate::engine::Specimen for NeutralCraftingWorld {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let mut offer = NeutralOffer::EMPTY;
        offer.tier = 1;
        offer.artifacts[0] = dotaoss_proto::ItemId(164);
        offer.artifact_count = 1;
        offer.enchantments[0] = dotaoss_proto::NeutralEnchantmentView {
            item: dotaoss_proto::ItemId(176),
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
                crafted_at: Some(u32::MAX),
                emitted: None,
            }],
        }
    }
}
