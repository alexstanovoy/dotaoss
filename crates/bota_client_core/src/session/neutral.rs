//! Private Madstone and crafting offers folded from events.

use bota_proto::{
    EventKind, ItemView, MAX_SEATS, NeutralCraftingView, NeutralEquipmentView, SlotId, Team,
    WorldView,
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
            body.kind == bota_proto::UnitKind::Hero
                && body.team == player.team
                && body.owner == Some(slot)
        })
        .find_map(|body| body.neutral)
}

/// Represents the equipped artifact in the inventory slot API.
pub fn neutral_as_item(eq: NeutralEquipmentView, owner: SlotId) -> Option<ItemView> {
    let def = bota_core::item_def(eq.artifact)?;
    Some(ItemView {
        alternate_action: None,
        id: eq.artifact,
        // When the equipped Gris-Gris is used its only charge removes the artifact.
        // The accumulated gold is a modifier counter, never an item charge.
        charges: (eq.artifact == bota_proto::ItemId::GRISGRIS).then_some(1),
        cooldown_left: eq.cooldown_left,
        mute_left: 0,
        mode: None,
        mana_cost: eq.mana_cost.unwrap_or(def.mana_cost),
        range: def.cast_range,
        aim: def.aim,
        owner,
        selling: eq.mana_cost.map(|_| false),
        dispenser: None,
        locked: eq.mana_cost.map(|_| false),
        disassembly: None,
        rune: None,
        expires_in: None,
        level: 1,
        sell_price: None,
    })
}

pub(crate) fn restated(event: &EventKind) -> bool {
    matches!(event, EventKind::NeutralCrafting(_))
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
            map: MapId(0),
            tick_rate: 30,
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
            secret_shops: Vec::new(),
            cheats: false,
            catalogue: bota_core::Catalogue::FULL.prefix(),
            neutral_items: true,
            rules: bota_proto::MatchRules {
                pregame_ticks: 900,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..bota_core::rules_for(MapId(0), bota_proto::RulePreset::SoloMid)
            },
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
        session.neutral.take(
            &[EventKind::NeutralCrafting(Box::new(NeutralCraftingView {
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
            }))],
            None,
            None,
        );
        assert_eq!(
            session.can_craft_neutral(0, 0),
            Verdict::Unknown(UnknownReason::HiddenState),
            "before the first snapshot arrives, can_craft_neutral must answer Unknown(HiddenState)"
        );
    }

    #[test]
    fn can_use_neutral_when_disabled_returns_neutral_items_disabled() {
        let info = MatchInfo {
            match_id: 1,
            map: MapId(0),
            tick_rate: 30,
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
            secret_shops: Vec::new(),
            cheats: false,
            catalogue: bota_core::Catalogue::FULL.prefix(),
            neutral_items: false,
            rules: bota_proto::MatchRules {
                pregame_ticks: 900,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..bota_core::rules_for(MapId(0), bota_proto::RulePreset::SoloMid)
            },
        };
        let statics = MatchStatic::new(&info).expect("statics");
        let session = ClientSession::seat(
            statics,
            SlotId(0),
            None,
            SessionOptions {
                ack: AckPolicy::Never,
                ..SessionOptions::default()
            },
        )
        .expect("session");
        assert_eq!(
            session.can_use_neutral(bota_proto::Target::None),
            Verdict::Illegal(bota_proto::RejectReason::NeutralItemsDisabled),
            "can_use_neutral must return NeutralItemsDisabled when match knob is off"
        );
    }
}
