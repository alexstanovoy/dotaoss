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

#[cfg(test)]
mod tests {
    use bota_proto::{
        EventKind, HeroId, ItemId, MapId, MatchInfo, NeutralCraftingView, NeutralEnchantmentView,
        ObjectiveSet, Pick, RuneSet, SlotId, Team, TickMode, Vec2,
    };

    use crate::{
        AckPolicy, ClientSession, MatchStatic, SessionOptions,
        order_legality::{UnknownReason, Verdict},
    };

    #[test]
    fn can_craft_neutral_before_first_snapshot_is_unknown_even_after_crafting_event() {
        let info = MatchInfo {
            match_id: 1,
            map: MapId(2),
            tick_rate: 30,
            pregame_ticks: 900,
            trees: Vec::new(),
            terrain_cells: 1,
            terrain_rle: vec![(1, 0x80)],
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks: vec![Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            }],
            shop: Vec::new(),
            fountains: [Vec2::ZERO; 2],
            shop_range: 0,
            secret_shops: Vec::new(),
            universal_shop: false,
            cheats: false,
            objectives: ObjectiveSet::NONE,
            runes: RuneSet::NONE,
            catalogue: bota_core::Catalogue::FULL.prefix(),
            neutral_items: true,
        };
        let statics = MatchStatic::new(&info).expect("statics");
        let mut session = ClientSession::seat(
            statics,
            SlotId(0),
            None,
            SessionOptions {
                ack: AckPolicy::Never,
                ..SessionOptions::default()
            },
        )
        .expect("session");

        // Before any snapshot or event arrives, legality is Unknown(HiddenState).
        assert_eq!(
            session.can_craft_neutral(0, 0),
            Verdict::Unknown(UnknownReason::HiddenState)
        );

        // Even if NeutralCrafting state is populated while `current` snapshot is still None,
        // the match clock is unknown — must NOT answer Illegal(NeutralTierLocked).
        session
            .neutral
            .take(&[EventKind::NeutralCrafting(Box::new(NeutralCraftingView {
                slot: SlotId(0),
                madstone: 6,
                madstone_cap: Some(6),
                crafted_tier: 0,
                recrafts: 0,
                offer_tier: Some(1),
                craft_cost: Some(6),
                artifacts: vec![ItemId(164)],
                enchantments: vec![NeutralEnchantmentView {
                    item: ItemId(176),
                    level: 1,
                }],
            }))]);
        assert_eq!(
            session.can_craft_neutral(0, 0),
            Verdict::Unknown(UnknownReason::HiddenState),
            "before the first snapshot arrives, can_craft_neutral must answer Unknown(HiddenState)"
        );
    }
}
