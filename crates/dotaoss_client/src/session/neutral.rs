//! Private Madstone and crafting offers folded from events.

use dotaoss_proto::{
    EventKind, MAX_SEATS, NeutralCraftingView, NeutralEquipmentView, SlotId, Team, WorldView,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct NeutralCrafting {
    crafting: [Option<NeutralCraftingView>; MAX_SEATS],
}

impl NeutralCrafting {
    pub(crate) fn take(
        &mut self,
        events: &[EventKind],
        world: Option<&WorldView>,
        viewer: Option<Team>,
    ) {
        if let Some(world) = world {
            self.prune(world, viewer);
        }
        for event in events {
            let EventKind::NeutralCrafting(view) = event else {
                continue;
            };
            let Some(entry) = self.crafting.get_mut(usize::from(view.slot.0)) else {
                continue;
            };
            if let (Some(team), Some(world)) = (viewer, world)
                && world.player(view.slot).is_none_or(|p| p.team != team)
            {
                continue;
            }
            *entry = Some((**view).clone());
        }
    }

    pub(crate) fn prune(&mut self, world: &WorldView, viewer: Option<Team>) {
        for (index, entry) in self.crafting.iter_mut().enumerate() {
            if world
                .player(SlotId(index as u8))
                .is_none_or(|p| viewer.is_some_and(|side| p.team != side))
            {
                *entry = None;
            }
        }
    }

    pub(crate) fn crafting(&self, slot: SlotId) -> Option<&NeutralCraftingView> {
        self.crafting.get(usize::from(slot.0))?.as_ref()
    }
}

pub(crate) fn neutral_in_view(view: &WorldView, slot: SlotId) -> Option<NeutralEquipmentView> {
    let player = view.player(slot)?;
    if let Some(body) = player.unit.and_then(|id| view.unit(id)) {
        return body.neutral;
    }
    if let Some(kit) = &player.kit {
        return kit.neutral;
    }
    view.units
        .iter()
        .filter(|body| {
            body.kind == dotaoss_proto::UnitKind::Hero
                && body.team == player.team
                && body.owner == Some(slot)
        })
        .find_map(|body| body.neutral)
}

/// Represents the equipped artifact in the inventory slot API.
pub use dotaoss_core::admission::neutral_as_item;

pub(crate) fn restated(event: &EventKind) -> bool {
    matches!(event, EventKind::NeutralCrafting(_))
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::{EventKind, ItemId, NeutralCraftingView, NeutralEnchantmentView, SlotId};

    use crate::{ClientSession, MatchStatic, SessionOptions, session::tests::test_match_info};
    use dotaoss_core::admission::{UnknownReason, Verdict};

    #[test]
    fn can_craft_neutral_before_first_snapshot_is_unknown_even_after_crafting_event() {
        let mut info = test_match_info();
        info.neutral_items = true;
        let statics = MatchStatic::new(&info).expect("statics");
        let mut session =
            ClientSession::seat(statics.clone(), SlotId(0), None, SessionOptions::default())
                .unwrap();

        // Before any snapshot or event arrives, legality is Unknown(HiddenState).
        assert_eq!(
            session.can_craft_neutral(0, 0),
            Verdict::Unknown(UnknownReason::HiddenState)
        );

        let events = &[EventKind::NeutralCrafting(Box::new(NeutralCraftingView {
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
        }))];
        // A seat requires a snapshot first. A replay can disclose an offer before one.
        let error = session.ingest_events(1, events, &mut ()).unwrap_err();
        assert!(matches!(
            error,
            crate::IngestError::Session(crate::SessionError::Stream(
                "server Events did not complete the pending snapshot tick"
            ))
        ));
        assert_eq!(session.my_neutral_crafting(), None);
        let mut session = ClientSession::spectator(statics, SessionOptions::default());
        session.ingest_events(1, events, &mut ()).unwrap();
        assert_eq!(session.neutral_crafting(SlotId(0)).unwrap().madstone, 6);
        assert_eq!(
            session.can_craft_neutral(0, 0),
            Verdict::Unknown(UnknownReason::HiddenState),
            "before the first snapshot arrives, can_craft_neutral must answer Unknown(HiddenState)"
        );
    }

    #[test]
    fn can_use_neutral_when_disabled_returns_neutral_items_disabled() {
        let statics = MatchStatic::new(&test_match_info()).unwrap();
        let session =
            ClientSession::seat(statics, SlotId(0), None, SessionOptions::default()).unwrap();
        assert_eq!(
            session.can_use_neutral(dotaoss_proto::Target::None),
            Verdict::Illegal(dotaoss_proto::RejectReason::NeutralItemsDisabled),
            "can_use_neutral must return NeutralItemsDisabled when match knob is off"
        );
    }
}
