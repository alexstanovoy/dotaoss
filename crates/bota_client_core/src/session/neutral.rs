//! Per-seat neutral crafting state (Madstone, offers) and equipped neutral slots folded from
//! restated events.

use bota_proto::{
    EventKind, ItemId, ItemView, MAX_SEATS, NeutralCraftingView, SlotId, Team, WorldView,
};

/// A hero's equipped neutral item, as told by [`EventKind::NeutralEquipped`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralEquipped {
    pub artifact: ItemId,
    pub enchantment: ItemId,
    pub enchantment_level: u8,
    pub tier: u8,
}

/// Runtime active/cooldown/cost state of a hero's neutral slot, as told by
/// [`EventKind::NeutralSlotState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralSlotState {
    pub ready_at: u32,
    pub active: bool,
    pub mana_cost: i32,
}

/// On-change neutral crafting facts retained by [`ClientSession`](crate::ClientSession).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct NeutralFacts {
    crafting: [Option<NeutralCraftingView>; MAX_SEATS],
    equipped: [Option<NeutralEquipped>; MAX_SEATS],
    slot_state: [Option<NeutralSlotState>; MAX_SEATS],
}

impl NeutralFacts {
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
            match event {
                EventKind::NeutralCrafting(view) => {
                    let index = usize::from(view.slot.0);
                    if index >= MAX_SEATS {
                        continue;
                    }
                    if let (Some(team), Some(world)) = (viewer, world)
                        && world.player(view.slot).is_none_or(|p| p.team != team)
                    {
                        self.crafting[index] = None;
                        continue;
                    }
                    if view.crafted_tier == 0 {
                        self.equipped[index] = None;
                        self.slot_state[index] = None;
                    }
                    self.crafting[index] = Some((**view).clone());
                }
                EventKind::NeutralEquipped {
                    slot,
                    artifact,
                    enchantment,
                    enchantment_level,
                    tier,
                } => {
                    let index = usize::from(slot.0);
                    if index >= MAX_SEATS {
                        continue;
                    }
                    if let (Some(team), Some(world)) = (viewer, world)
                        && !slot_visible_to(world, *slot, team)
                    {
                        continue;
                    }
                    if *tier == 0 {
                        self.equipped[index] = None;
                        self.slot_state[index] = None;
                    } else {
                        self.equipped[index] = Some(NeutralEquipped {
                            artifact: *artifact,
                            enchantment: *enchantment,
                            enchantment_level: *enchantment_level,
                            tier: *tier,
                        });
                    }
                }
                EventKind::NeutralSlotState {
                    slot,
                    ready_at,
                    active,
                    mana_cost,
                } => {
                    let index = usize::from(slot.0);
                    if index >= MAX_SEATS {
                        continue;
                    }
                    let mut enemy = false;
                    if let (Some(team), Some(world)) = (viewer, world) {
                        if !slot_visible_to(world, *slot, team) {
                            continue;
                        }
                        enemy = world.player(*slot).is_some_and(|p| p.team != team);
                    }
                    self.slot_state[index] = Some(NeutralSlotState {
                        ready_at: if enemy { 0 } else { *ready_at },
                        active: *active,
                        mana_cost: *mana_cost,
                    });
                }
                _ => {}
            }
        }
    }

    /// Drops absent seats and entries disallowed for `viewer`: enemy crafting is always cleared
    /// for side-scoped streams, and fogged enemy equipped/slot_state facts are cleared on every
    /// tick so live cooldowns and unseen slots never leak across normal ticks or `ViewAs` switches.
    pub(crate) fn prune(&mut self, world: &WorldView, viewer: Option<Team>) {
        for index in 0..MAX_SEATS {
            let slot = SlotId(index as u8);
            let Some(player) = world.player(slot) else {
                self.crafting[index] = None;
                self.equipped[index] = None;
                self.slot_state[index] = None;
                continue;
            };
            if let Some(team) = viewer
                && player.team != team
            {
                self.crafting[index] = None;
                if !slot_visible_to(world, slot, team) {
                    self.equipped[index] = None;
                    self.slot_state[index] = None;
                }
            }
        }
    }

    pub(crate) fn crafting(&self, slot: SlotId) -> Option<&NeutralCraftingView> {
        self.crafting.get(usize::from(slot.0))?.as_ref()
    }

    pub(crate) fn equipped(&self, slot: SlotId) -> Option<NeutralEquipped> {
        *self.equipped.get(usize::from(slot.0))?
    }

    pub(crate) fn slot_state(&self, slot: SlotId) -> Option<NeutralSlotState> {
        *self.slot_state.get(usize::from(slot.0))?
    }

    /// Synthesizes an [`ItemView`] for the neutral slot at `tick` from the folded
    /// [`NeutralEquipped`] and [`NeutralSlotState`] facts.
    pub(crate) fn item_view(&self, slot: SlotId, tick: u32) -> Option<ItemView> {
        let eq = self.equipped(slot)?;
        let def = bota_core::item_def(eq.artifact)?;
        let state = self.slot_state(slot);
        Some(ItemView {
            id: eq.artifact,
            charges: None,
            cooldown_left: state.map_or(0, |s| s.ready_at.saturating_sub(tick)),
            mute_left: 0,
            mode: None,
            mana_cost: state.map_or(def.mana_cost, |s| s.mana_cost),
            range: def.cast_range,
            aim: def.aim,
            for_sale: false,
            owner: slot,
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: eq.tier,
        })
    }
}

/// Whether `team` may observe `slot`'s equipped neutral item in `world`.
pub(crate) fn slot_visible_to(world: &WorldView, slot: SlotId, team: Team) -> bool {
    let Some(player) = world.player(slot) else {
        return false;
    };
    player.team == team
        || world.units.iter().any(|unit| {
            unit.team == player.team
                && unit.kind == bota_proto::UnitKind::Hero
                && unit.owner == Some(slot)
                && unit.seen_by.is_none_or(|by| by.by(team))
        })
}

/// Whether an event is a neutral state update folded onto [`NeutralFacts`] rather than a one-shot
/// combat occurrence.
pub(crate) fn restated(event: &EventKind) -> bool {
    matches!(
        event,
        EventKind::NeutralCrafting(_)
            | EventKind::NeutralEquipped { .. }
            | EventKind::NeutralSlotState { .. }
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

    #[test]
    fn neutral_slot_state_active_flag_is_folded_and_readable() {
        let mut facts = super::NeutralFacts::default();
        let cup = bota_core::item_by_key("item_kobold_cup").expect("cup");
        let ench = bota_core::item_by_key("item_enhancement_quickened").expect("quickened");
        facts.take(
            &[
                EventKind::NeutralEquipped {
                    slot: SlotId(0),
                    artifact: cup,
                    enchantment: ench,
                    enchantment_level: 1,
                    tier: 1,
                },
                EventKind::NeutralSlotState {
                    slot: SlotId(0),
                    ready_at: 250,
                    active: true,
                    mana_cost: 40,
                },
            ],
            None,
            None,
        );
        assert_eq!(facts.slot_state(SlotId(0)).map(|s| s.active), Some(true));
        let view = facts.item_view(SlotId(0), 100).expect("item_view");
        assert_eq!(view.id, cup);
        assert_eq!(view.cooldown_left, 150);
        assert_eq!(view.mana_cost, 40);
        let expired = facts.item_view(SlotId(0), 300).expect("expired view");
        assert_eq!(expired.cooldown_left, 0);
    }

    #[test]
    fn view_as_switch_from_full_to_one_team_clears_enemy_crafting_and_unseen_slot() {
        use bota_proto::{PlayerView, WorldView};

        let mut facts = super::NeutralFacts::default();
        let cup = bota_core::item_by_key("item_kobold_cup").expect("cup");
        let ench = bota_core::item_by_key("item_enhancement_quickened").expect("quickened");
        let craft = |slot: SlotId, madstone: u16, crafted_tier: u8| {
            EventKind::NeutralCrafting(Box::new(NeutralCraftingView {
                slot,
                madstone,
                madstone_cap: Some(6),
                crafted_tier,
                recrafts: 0,
                offer_tier: Some(1),
                craft_cost: Some(6),
                artifacts: vec![cup],
                enchantments: vec![NeutralEnchantmentView {
                    item: ench,
                    level: 1,
                }],
            }))
        };
        let player = |slot: SlotId, team: Team, hero: HeroId| PlayerView {
            slot,
            team,
            hero,
            unit: None,
            level: 1,
            xp: 0,
            gold: None,
            stash: None,
            kit: None,
            kills: 0,
            deaths: 0,
            assists: 0,
            last_hits: 0,
            denies: 0,
            respawn_left: 0,
            creep_score: None,
            seen_at: None,
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: None,
            courier_bag: None,
            courier_respawn_left: None,
            current_net_worth: None,
            scepter_active: None,
        };
        let full_view = WorldView {
            tick: 10,
            viewer: None,
            players: vec![
                player(SlotId(0), Team::Radiant, HeroId::SHADOW_FIEND),
                player(SlotId(1), Team::Dire, HeroId::PUDGE),
            ],
            ..WorldView::default()
        };
        facts.take(
            &[
                craft(SlotId(0), 6, 1),
                craft(SlotId(1), 5, 1),
                EventKind::NeutralEquipped {
                    slot: SlotId(0),
                    artifact: cup,
                    enchantment: ench,
                    enchantment_level: 1,
                    tier: 1,
                },
                EventKind::NeutralEquipped {
                    slot: SlotId(1),
                    artifact: cup,
                    enchantment: ench,
                    enchantment_level: 1,
                    tier: 1,
                },
                EventKind::NeutralSlotState {
                    slot: SlotId(1),
                    ready_at: 200,
                    active: true,
                    mana_cost: 40,
                },
            ],
            Some(&full_view),
            None,
        );
        assert!(facts.crafting(SlotId(0)).is_some());
        assert!(facts.crafting(SlotId(1)).is_some());
        assert!(facts.equipped(SlotId(1)).is_some());

        // Switch ViewAs from None -> Some(Radiant): Dire hero is not in `units` (fogged).
        let radiant_view = WorldView {
            tick: 11,
            viewer: Some(Team::Radiant),
            players: full_view.players.clone(),
            ..WorldView::default()
        };
        facts.prune(&radiant_view, Some(Team::Radiant));
        assert!(facts.crafting(SlotId(0)).is_some());
        assert!(
            facts.crafting(SlotId(1)).is_none(),
            "enemy Madstone/offers must clear immediately on ViewAs(Radiant)"
        );
        assert!(
            facts.equipped(SlotId(1)).is_none(),
            "unseen enemy neutral slot must clear on ViewAs(Radiant)"
        );
        assert!(facts.slot_state(SlotId(1)).is_none());

        // Hero reset (crafted_tier == 0) clears equipped slot and slot state.
        facts.take(
            &[craft(SlotId(0), 0, 0)],
            Some(&radiant_view),
            Some(Team::Radiant),
        );
        assert!(facts.equipped(SlotId(0)).is_none());
        assert!(facts.slot_state(SlotId(0)).is_none());
    }

    fn dire_pudge_unit(idx: u32) -> bota_proto::UnitView {
        use bota_proto::{Angle, Attributes, EntityId, Fixed, StatusFlags, UnitKind, UnitView};
        UnitView {
            id: EntityId { idx, generation: 1 },
            kind: UnitKind::Hero,
            team: Team::Dire,
            pos: Vec2::ZERO,
            facing: Angle::default(),
            hp: 600,
            max_hp: 600,
            mana: 300,
            max_mana: 300,
            move_speed: Fixed::from_int(300),
            attack_damage: 50,
            attack_range: Fixed::from_int(150),
            attack_time: 1700,
            attack_point: 300,
            attack_speed: 100,
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            vision_radius: Fixed::from_int(1800),
            true_sight_radius: Fixed::ZERO,
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(HeroId::PUDGE),
            owner: Some(SlotId(1)),
            level: 1,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            attack_damage_min: 50,
            attack_damage_max: 50,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            town_portal: None,
            neutral: None,
            cast: None,
            queue: Vec::new(),
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            attack_speed_fraction: 0,
            ability_layout_epoch: 0,
            active_item: None,
        }
    }

    #[test]
    fn enemy_neutral_equipped_survives_when_illusion_masks_player_unit() {
        use bota_proto::{PlayerView, WorldView};

        let mut facts = super::NeutralFacts::default();
        let mut dire_player = PlayerView {
            slot: SlotId(1),
            team: Team::Dire,
            hero: HeroId::PUDGE,
            // Server clears `player.unit` to None for enemy viewers while any illusion exists.
            unit: None,
            level: 1,
            xp: 0,
            gold: None,
            stash: None,
            kit: None,
            kills: 0,
            deaths: 0,
            assists: 0,
            last_hits: 0,
            denies: 0,
            respawn_left: 0,
            creep_score: None,
            seen_at: None,
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: None,
            courier_bag: None,
            courier_respawn_left: None,
            current_net_worth: None,
            scepter_active: None,
        };
        let real_unit = dire_pudge_unit(2);
        let illusion_unit = dire_pudge_unit(42);
        let view_with_illusion = WorldView {
            tick: 20,
            viewer: Some(Team::Radiant),
            players: vec![dire_player.clone()],
            units: vec![real_unit.clone(), illusion_unit],
            ..WorldView::default()
        };
        facts.take(
            &[EventKind::NeutralEquipped {
                slot: SlotId(1),
                artifact: ItemId(164),
                enchantment: ItemId(176),
                enchantment_level: 1,
                tier: 1,
            }],
            Some(&view_with_illusion),
            Some(Team::Radiant),
        );
        assert!(
            facts.equipped(SlotId(1)).is_some(),
            "NeutralEquipped must be accepted when enemy hero/illusion is visible with player.unit == None"
        );
        // Once the illusion expires and `player.unit` is restored, equipped fact stays visible.
        dire_player.unit = Some(real_unit.id);
        let view_after = WorldView {
            tick: 21,
            viewer: Some(Team::Radiant),
            players: vec![dire_player],
            units: vec![real_unit],
            ..WorldView::default()
        };
        facts.prune(&view_after, Some(Team::Radiant));
        assert!(
            facts.equipped(SlotId(1)).is_some(),
            "NeutralEquipped must remain after illusion expires"
        );
        // Enemy NeutralSlotState must NEVER leak ready_at / cooldown_left under a team viewer.
        facts.take(
            &[EventKind::NeutralSlotState {
                slot: SlotId(1),
                ready_at: 900,
                active: true,
                mana_cost: 50,
            }],
            Some(&view_after),
            Some(Team::Radiant),
        );
        assert_eq!(
            facts.slot_state(SlotId(1)).map(|s| s.ready_at),
            Some(0),
            "enemy NeutralSlotState ready_at must be redacted to 0 under a team viewer"
        );
        assert_eq!(
            facts.item_view(SlotId(1), 21).map(|i| i.cooldown_left),
            Some(0),
            "enemy neutral item_view must never expose cooldown_left"
        );
    }
}
