//! Per-match and per-seat state for Dota 7.42 neutral item crafting and the dedicated neutral
//! slot.

use dotaoss_core::NeutralOffer;

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{IdleState, ItemStack};

/// Tag under which enabled neutral crafting state enters the world fingerprint.
pub const NEUTRAL_CRAFTING_HASH_TAG: u8 = 0xEB;

/// The crafted neutral item sitting in a hero's dedicated neutral slot: its artifact, its
/// enchantment, and the 1-based tier at which it was crafted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct NeutralSlot {
    pub artifact: ItemStack,
    pub enchantment: ItemStack,
    pub tier: u8,
}

impl NeutralSlot {
    /// Sentinel `ItemId` representing an omitted half when `Cheat::EquipNeutral` equips only an
    /// artifact or only an enchantment. Never a valid catalog item (`item_def` returns `None`).
    pub const EMPTY_ITEM: dotaoss_proto::ItemId = dotaoss_proto::ItemId(u16::MAX);

    #[inline]
    pub fn artifact_id(&self) -> Option<dotaoss_proto::ItemId> {
        if self.artifact.id == Self::EMPTY_ITEM {
            None
        } else {
            Some(self.artifact.id)
        }
    }

    #[inline]
    pub fn enchantment_view(&self) -> Option<dotaoss_proto::NeutralEnchantmentView> {
        if self.enchantment.id == Self::EMPTY_ITEM {
            None
        } else {
            Some(dotaoss_proto::NeutralEnchantmentView {
                item: self.enchantment.id,
                level: self.enchantment.level,
            })
        }
    }
}

/// Completed craft snapshot for one tier, retained for multi-tier [`NeutralOfferView`] projection
/// (projection-only, excluded from `StateHash`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CraftedTierRecord {
    pub offer: NeutralOffer,
    pub selected_artifact: dotaoss_proto::ItemId,
    pub selected_enchantment: dotaoss_proto::NeutralEnchantmentView,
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
    /// Previously crafted tier offers and choices (`index = tier - 1`, projection-only).
    pub tier_history: [Option<CraftedTierRecord>; dotaoss_proto::limits::MAX_NEUTRAL_TIERS],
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
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, IdleState)]
#[state_hash(ext = NEUTRAL_CRAFTING_HASH_TAG)]
pub struct NeutralCraftingWorld {
    pub enabled: bool,
    pub seats: Vec<NeutralCraftingSeat>,
}

#[cfg(any(test, feature = "testing"))]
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
                tier_history: [None; dotaoss_proto::limits::MAX_NEUTRAL_TIERS],
            }],
        }
    }
}
