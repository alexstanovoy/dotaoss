//! Client-core action tracking, double-tap, channel-stop, and dead-hero stash parity RED tests.

#![allow(clippy::too_many_lines, clippy::float_arithmetic)]

use bota_client_core::{
    ItemUseObservation, ItemUseRefusal,
    bot_actions::{
        BotAction, BotActionEffect, BotActionImpact, BotActionMode, BotActionType, BotActionView,
        BotActions,
    },
};
use bota_proto::{
    AbilityId, AbilitySlot, Angle, Attributes, CastView, EntityId, Fixed, HeroId, Order, SlotId,
    StatusFlags, Target, Team, UnitKind, UnitView, Vec2,
};

fn make_hero(id: u32, hero: HeroId, pos: Vec2) -> UnitView {
    UnitView {
        activity: Default::default(),
        objective_ready: None,
        deny: None,
        barriers: Vec::new(),
        id: EntityId {
            idx: id,
            generation: 1,
        },
        kind: UnitKind::Hero,
        team: Team::Radiant,
        pos,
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
        armor: Fixed::from_int(3),
        magic_resist: Fixed::from_ratio(1, 4),
        collision: Fixed::from_int(24),
        bound: Fixed::from_int(24),
        vision_radius: Some(Fixed::from_int(1800)),
        true_sight_radius: Some(Fixed::ZERO),
        statuses: StatusFlags::default(),
        attributes: Attributes::default(),
        primary: None,
        hero: Some(hero),
        owner: Some(SlotId(0)),
        level: 6,
        abilities: Vec::new(),
        items: vec![None; 9],
        effects: Vec::new(),
        attack_damage_min: 48,
        attack_damage_max: 52,
        hp_regen: Fixed::from_int(2),
        mana_regen: Fixed::from_int(1),
        town_portal: None,
        neutral_creep: None,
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
        controllable_by: None,
        is_illusion: false,
        model_team_override: None,
        neutral: None,
        control_host: None,
        template: None,
        summoned_by: None,
    }
}

struct StubActionView {
    tick: u32,
    unit: UnitView,
    item_used: Option<ItemUseObservation>,
}

impl BotActionView for StubActionView {
    fn tick(&self) -> u32 {
        self.tick
    }

    fn visible_unit(&self, id: EntityId) -> Option<&UnitView> {
        (self.unit.id == id).then_some(&self.unit)
    }

    fn damage_dealt_at(&self, _source: EntityId) -> Option<u32> {
        None
    }

    fn impacts(&self) -> impl Iterator<Item = BotActionImpact> {
        std::iter::empty()
    }

    fn item_use_observation(&self, _source: EntityId) -> Option<ItemUseObservation> {
        self.item_used
    }

    fn item_use_refusal(&self, _source: EntityId) -> Option<ItemUseRefusal> {
        None
    }
}

#[test]
fn bot_actions_does_not_complete_queued_ability_from_unrelated_ongoing_cast() {
    let mut hero = make_hero(1, HeroId::SHADOW_FIEND, Vec2::from_ints(8000, 5000));
    hero.cast = Some(CastView {
        ability: Some(AbilityId::RAZE_NEAR),
        goes_off_in: 10,
    });
    let mut actions = BotActions::default();
    actions.bind(Some(hero.id));
    let queued = BotAction {
        kind: BotActionType::UseAbility,
        order: Order::Cast {
            slot: AbilitySlot(1),
            target: Target::None,
        },
        once: false,
        effect: Some(BotActionEffect::Ability(AbilityId::RAZE_MID)),
    };
    actions
        .request(queued, BotActionMode::Queue)
        .expect("queue Raze Mid");

    let v1 = StubActionView {
        tick: 10,
        unit: hero.clone(),
        item_used: None,
    };
    let emitted = actions.update(&v1);
    assert_eq!(emitted, Some(queued.order), "fixture: queued cast started");
    assert_eq!(actions.current_type(), BotActionType::UseAbility);

    // Next tick: unit.cast is still the earlier RAZE_NEAR windup; RAZE_MID has not begun yet.
    let v2 = StubActionView {
        tick: 11,
        unit: hero.clone(),
        item_used: None,
    };
    let _ = actions.update(&v2);
    assert_eq!(
        actions.current_type(),
        BotActionType::UseAbility,
        "RAZE_MID must not be marked finished just because unrelated RAZE_NEAR is in unit.cast"
    );
}

#[cfg(feature = "ui")]
mod ui_parity {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::make_hero;
    use bota_client_core::{
        BAG_SLOTS, LiveLink, Source,
        ui::{App, ChannelStops, Intent, Press, Slot, press},
    };
    use bota_core::{Catalogue, DOTA_ID, item_by_key, map_of, rules_for};
    use bota_proto::{
        AbilityId, AbilityView, Aim, ChannelView, ClientMsg, Disassembly, EntityId, HeroId,
        HeroUpgrades, ItemId, ItemSlot, ItemView, MatchInfo, Order, Pick, PlayerView, RulePreset,
        ServerMsg, ShopZoneView, SlotId, Target, Team, TickMode, UnitView, Vec2, WorldView,
    };

    struct MockLink {
        sent: Rc<RefCell<Vec<ClientMsg>>>,
    }

    impl LiveLink for MockLink {
        fn poll(&mut self) -> Vec<ServerMsg> {
            Vec::new()
        }

        fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
            self.sent.borrow_mut().push(msg.clone());
            Ok(())
        }

        fn is_closed(&self) -> bool {
            false
        }
    }

    fn mock_app() -> (App, Rc<RefCell<Vec<ClientMsg>>>) {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let app = App::new(Source::Live(Box::new(MockLink {
            sent: Rc::clone(&sent),
        })));
        (app, sent)
    }

    fn base_match_info(hero: HeroId) -> MatchInfo {
        let map = map_of(DOTA_ID);
        MatchInfo {
            match_id: 742,
            map: DOTA_ID,
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: 288,
            terrain_rle: vec![(65_000, 0x80), (17_944, 0x80)],
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks: vec![Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero,
            }],
            shop: Vec::new(),
            fountains: map.fountains,
            cheats: false,
            catalogue: Catalogue::FULL.prefix(),
            secret_shops: map
                .secret_shops
                .iter()
                .map(|shop| ShopZoneView {
                    pos: shop.pos,
                    corners: shop.corners.to_vec(),
                })
                .collect(),
            neutral_items: true,
            rules: rules_for(DOTA_ID, RulePreset::Default),
        }
    }

    fn make_item(id: ItemId, aim: Option<Aim>) -> ItemView {
        ItemView {
            alternate_action: None,
            id,
            charges: None,
            cooldown_left: 0,
            mute_left: 0,
            mode: None,
            mana_cost: 0,
            range: 1200,
            aim,
            owner: SlotId(0),
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        }
    }

    fn make_ability(id: AbilityId, aim: Aim) -> AbilityView {
        AbilityView {
            alternate_action: None,
            enabled: Some(true),
            visible: true,
            id,
            level: Some(1),
            max_level: 4,
            cooldown_left: 0,
            mana_cost: Some(0),
            range: Some(600),
            aim,
            passive: false,
            on: false,
            learnable: Some(false),
            charges: 0,
            charge_restore_left: 0,
            courier_role: bota_core::ability_def(id).and_then(|def| def.courier_role),
        }
    }

    fn make_player(unit: Option<EntityId>, dead: bool) -> PlayerView {
        PlayerView {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::SHADOW_FIEND,
            unit,
            level: 6,
            xp: 0,
            gold: Some(1000),
            stash: Some(vec![None; 6]),
            kit: None,
            kills: 0,
            deaths: u16::from(dead),
            assists: 0,
            respawn_left: if dead { 300 } else { 0 },
            creep_score: None,
            seen_at: Some(1),
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: Some(HeroUpgrades::default()),
            scepter_active: Some(false),
            current_net_worth: Some(1000),
            courier_bag: None,
            courier_respawn_left: None,
            reliable_gold: Some(0),
            abandoned: false,
            death_cost: None,
            death_time: None,
        }
    }

    fn snapshot(tick: u32, units: Vec<UnitView>, players: Vec<PlayerView>) -> ServerMsg {
        ServerMsg::Snapshot {
            view: WorldView {
                tick,
                viewer: Some(Team::Radiant),
                units,
                players,
                ..WorldView::default()
            },
        }
    }

    #[test]
    fn double_tap_blink_dagger_self_casts_toward_fountain_and_enemy_items_never_self_cast() {
        let (mut app, _) = mock_app();
        let map = map_of(DOTA_ID);
        let orchid = item_by_key("item_orchid").expect("Orchid ID");
        let mut hero = make_hero(1, HeroId::SHADOW_FIEND, Vec2::from_ints(8000, 5000));
        hero.items[0] = Some(make_item(ItemId::BLINK_DAGGER, Some(Aim::Point)));
        hero.items[1] = Some(make_item(orchid, Some(Aim::Unit)));
        let dagon = item_by_key("item_dagon").expect("Dagon ID");
        hero.items[2] = Some(make_item(dagon, Some(Aim::Unit)));
        hero.items[6] = Some(make_item(ItemId::ELDWURMS_EDDA, Some(Aim::Own)));
        let player = make_player(Some(hero.id), false);

        app.my_slot = Some(SlotId(0));
        app.handle(ServerMsg::MatchStart {
            info: base_match_info(HeroId::SHADOW_FIEND),
        });
        app.handle(snapshot(1, vec![hero], vec![player]));

        // 1) Double-tapping Blink Dagger must self-cast toward fountain (just like Swift Blink).
        app.aiming = Some(Slot::Item(0));
        assert_eq!(
            press(&app, Slot::Item(0), false),
            Press::Send(Order::Use {
                slot: ItemSlot(0),
                target: Target::Pos(map.fountains[0]),
            }),
            "double-tapping Blink Dagger must cast toward Radiant fountain"
        );

        // 2) Double-tapping an enemy-only item (Orchid) must NOT send Target::Unit(own_hero).
        for slot in [Slot::Item(1), Slot::Item(2)] {
            app.aiming = Some(slot);
            assert_eq!(
                press(&app, slot, false),
                Press::Nothing,
                "double-tapping an enemy-only item must not self-target the hero"
            );
        }

        // 3) Pressing Eldwurm's Edda in backpack slot 6 must NOT enter aiming mode.
        app.aiming = None;
        assert_eq!(
            press(&app, Slot::Item(6), false),
            Press::Nothing,
            "Eldwurm's Edda in backpack slot 6 is unusable and must not enter aim"
        );
    }

    #[test]
    fn casting_non_interrupting_spell_during_channel_preserves_held_order() {
        let (mut app, sent) = mock_app();
        let mango = item_by_key("item_enchanted_mango").expect("item_enchanted_mango");
        let mut hero = make_hero(1, HeroId::DROW_RANGER, Vec2::from_ints(8000, 5000));
        hero.statuses.bits |= bota_proto::StatusFlags::CHANNELLING;
        hero.abilities = vec![
            make_ability(AbilityId::FROST_ARROWS, Aim::Unit),
            make_ability(AbilityId::GUST, Aim::Point),
            make_ability(AbilityId::MULTISHOT, Aim::Point),
            make_ability(AbilityId::GLACIER, Aim::Own),
        ];
        let mut mango_item = make_item(mango, Some(Aim::Own));
        mango_item.charges = Some(1);
        hero.items[0] = Some(mango_item);
        hero.channel = Some(ChannelView {
            ability: AbilityId::MULTISHOT,
            elapsed: 10,
        });
        let mut player = make_player(Some(hero.id), false);
        player.hero = HeroId::DROW_RANGER;

        app.my_slot = Some(SlotId(0));
        app.channel_stops = ChannelStops {
            teleport: true,
            channels: true,
        };
        app.handle(ServerMsg::MatchStart {
            info: base_match_info(HeroId::DROW_RANGER),
        });
        app.handle(snapshot(1, vec![hero.clone()], vec![player.clone()]));

        let move_order = Order::Move {
            target: Target::Pos(Vec2::from_ints(8300, 5000)),
        };
        app.send_order(move_order);
        assert!(
            sent.borrow().is_empty(),
            "fixture: Move must be held while Multishot channel is active"
        );

        // Enchanted Mango has ignores_channel = true: it goes straight through without breaking
        // the active Multishot channel, and must not wipe the held post-channel Move order.
        app.send_order(Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        });
        assert_eq!(
            sent.borrow().len(),
            1,
            "fixture: Enchanted Mango (ignores_channel) sends immediately during Multishot"
        );

        hero.channel = None;
        hero.statuses.bits &= !bota_proto::StatusFlags::CHANNELLING;
        app.handle(snapshot(2, vec![hero], vec![player]));
        let orders: Vec<Order> = sent
            .borrow()
            .iter()
            .filter_map(|msg| match msg {
                ClientMsg::Order { order, .. } => Some(*order),
                _ => None,
            })
            .collect();
        assert!(
            orders.contains(&move_order),
            "using an ignores_channel item during Multishot must not wipe the held post-channel Move order; sent={orders:?}"
        );
    }

    #[test]
    fn dead_hero_stash_disassemble_intent_is_not_dropped_when_dead_hero_is_selected() {
        let (mut app, sent) = mock_app();
        let hero = make_hero(1, HeroId::SHADOW_FIEND, Vec2::from_ints(8000, 5000));
        let mut player = make_player(Some(hero.id), true);
        let mut bracer = make_item(ItemId::BRACER, None);
        bracer.disassembly = Some(Disassembly::Window { ticks_left: 300 });
        player.stash.as_mut().expect("stash")[0] = Some(bracer);

        app.my_slot = Some(SlotId(0));
        app.handle(ServerMsg::MatchStart {
            info: base_match_info(HeroId::SHADOW_FIEND),
        });
        app.handle(snapshot(1, Vec::new(), vec![player]));

        app.act(Intent::SelectHero);
        let stash_slot = BAG_SLOTS;
        assert!(
            app.can_disassemble(stash_slot),
            "fixture: dead hero's stash Bracer is disassemblable"
        );
        app.act(Intent::Disassemble(stash_slot));

        let sent_disassemble = sent.borrow().iter().any(|msg| {
            matches!(
                msg,
                ClientMsg::Order {
                    order: Order::Disassemble { slot },
                    ..
                } if *slot == ItemSlot(stash_slot)
            )
        });
        assert!(
            sent_disassemble,
            "selecting the dead hero must not drop stash Disassemble/Swap/Sell/CombineLock intents"
        );
    }
}
