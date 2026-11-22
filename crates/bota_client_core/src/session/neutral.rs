//! Per-seat neutral crafting state (Madstone, offers) and equipped neutral slots folded from
//! restated events.

use bota_proto::{EventKind, ItemId, MAX_SEATS, NeutralCraftingView, SlotId};

/// A hero's equipped neutral item, as told by [`EventKind::NeutralEquipped`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralEquipped {
    pub artifact: ItemId,
    pub enchantment: ItemId,
    pub enchantment_level: u8,
    pub tier: u8,
}

/// Restated neutral crafting facts retained by [`ClientSession`](crate::ClientSession).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct NeutralFacts {
    crafting: [Option<NeutralCraftingView>; MAX_SEATS],
    equipped: [Option<NeutralEquipped>; MAX_SEATS],
}

impl NeutralFacts {
    pub(crate) fn take(&mut self, events: &[EventKind]) {
        for event in events {
            match event {
                EventKind::NeutralCrafting(view) => {
                    let index = usize::from(view.slot.0);
                    if index < MAX_SEATS {
                        self.crafting[index] = Some((**view).clone());
                    }
                }
                EventKind::NeutralEquipped {
                    slot,
                    artifact,
                    enchantment,
                    enchantment_level,
                    tier,
                } => {
                    let index = usize::from(slot.0);
                    if index < MAX_SEATS {
                        self.equipped[index] = Some(NeutralEquipped {
                            artifact: *artifact,
                            enchantment: *enchantment,
                            enchantment_level: *enchantment_level,
                            tier: *tier,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    pub(crate) fn crafting(&self, slot: SlotId) -> Option<&NeutralCraftingView> {
        self.crafting.get(usize::from(slot.0))?.as_ref()
    }

    pub(crate) fn equipped(&self, slot: SlotId) -> Option<NeutralEquipped> {
        *self.equipped.get(usize::from(slot.0))?
    }
}

/// Whether an event is a restated neutral crafting fact rather than a one-shot occurrence.
pub(crate) fn restated(event: &EventKind) -> bool {
    matches!(
        event,
        EventKind::NeutralCrafting(_) | EventKind::NeutralEquipped { .. }
    )
}
