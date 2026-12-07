//! Client-core, UI, BotActions, and replay team-projection parity tests driven by real
//! `TestServer` wire snapshots and replays (zero synthetic `WorldView` / `UnitView` stubs).

use std::collections::VecDeque;

use bota_client_core::bot_actions::{
    BotAction, BotActionEffect, BotActionMode, BotActionType, BotActions,
};
use bota_client_core::courier::CourierCommand;
use bota_client_core::order_legality::{UnknownReason, Verdict};
use bota_client_core::shop::{PurchaseAvailability, purchase_availability};
use bota_client_core::ui::{ChannelStops, Intent, Press, Slot, press};
use bota_client_core::{BAG_SLOTS, IssuedOrder, Seated, Transport, play};
use bota_core::{DOTA_ID, item_by_key, map_of};
use bota_proto::{
    AbilityId, AbilitySlot, ClientMsg, EffectId, Fixed, HeroId, ItemId, ItemSlot, MatchStats,
    Order, PlayerId, RejectReason, ServerMsg, SlotId, Target, Team, TickMode, UnitKind, Vec2,
};
use bota_replay::project::project_view_for_team;
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, master_key_for_neutral, ms, neutral_tier_of, secs,
};

struct ScriptedTransport {
    inbound: VecDeque<ServerMsg>,
    outbound: Vec<ClientMsg>,
}

impl Transport for ScriptedTransport {
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
        Ok(self.inbound.pop_front())
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        self.outbound.push(msg.clone());
        Ok(())
    }
}

#[test]
fn dead_hero_client_legality_matches_wire_for_empty_sell_unlearnable_and_living_courier_sell() {
    let (mut srv, [axe]) = TestServer::builder()
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::AXE)
            .learn(AbilityId::BERSERKERS_CALL, 1)
            .gold(2000)])
        .build();

    let courier = srv.courier_unit(axe);
    let courier_id = srv.unit_view(courier).id;

    // Kill Axe so hero is dead with empty bag, 0 unspent skill points, and living courier at shop.
    srv.hero(axe).suicide();
    srv.wait_for_death(axe, secs(2.0));

    // SHOP-20 (1): dead hero selling empty bag slot reports EmptySlot (not HeroDead), matching wire.
    assert_eq!(
        srv.assert_exact_parity(axe, None, Order::Sell { slot: ItemSlot(0) }, false),
        Verdict::Illegal(RejectReason::EmptySlot),
        "dead Order::Sell on an empty slot must match server EmptySlot"
    );

    // SHOP-20 (2): dead hero attempting Order::Learn with learnable == Some(false) reports CannotLearn.
    assert_eq!(
        srv.assert_exact_parity(
            axe,
            None,
            Order::Learn {
                slot: AbilitySlot(0)
            },
            false,
        ),
        Verdict::Illegal(RejectReason::CannotLearn),
        "dead Order::Learn on unlearnable slot must return Illegal(CannotLearn)"
    );

    // Fill the dead hero's 9 bag slots + 1 stash slot with post-fall Circlets so stash slot 0
    // holds a post-fall Circlet, then load it onto the living courier standing at the home shop.
    for _ in 0..=usize::from(BAG_SLOTS) {
        srv.hero(axe).buy(ItemId::CIRCLET);
    }
    srv.unit(courier)
        .move_item(ItemSlot(BAG_SLOTS), ItemSlot(0));
    srv.wait_until(secs(1.0), "courier holds post-fall Circlet", |s| {
        s.unit_view(courier).has_item(ItemId::CIRCLET)
    });

    // SHOP-20 (5): living courier standing at home shop selling owner's post-fall item while hero
    // is dead is Legal (not Unknown(PurchaseHistory)).
    assert_eq!(
        srv.assert_exact_parity(
            axe,
            Some(courier_id),
            Order::Sell { slot: ItemSlot(0) },
            false,
        ),
        Verdict::Legal,
        "living courier selling owner's item at home shop while hero is dead must be Legal"
    );
}

#[test]
fn shop_availability_rejects_duplicate_shard_and_prioritizes_placement_before_out_of_stock() {
    let shard_id = item_by_key("item_aghanims_shard").expect("item_aghanims_shard");
    let (mut srv, [axe]) = TestServer::builder()
        .no_creeps()
        .at_game_time(15 * 60 + 5)
        .seats([SeatSpec::radiant(HeroId::AXE).gold(10_000)])
        .build();

    // SHOP-20 (3a): after obtaining Aghanim's Shard, duplicate purchase is not Available.
    srv.hero(axe).shard();
    let avail_shard = purchase_availability(
        srv.view_of(axe).as_view(),
        srv.player(axe).as_view(),
        srv.session(axe).statics(),
        shard_id,
    );
    assert_ne!(
        avail_shard,
        PurchaseAvailability::Available,
        "duplicate Aghanim's Shard must not report Available when already owned"
    );
    assert!(
        !srv.hero(axe)
            .try_order(Order::Buy { item: shard_id })
            .is_accepted(),
        "wire server must reject duplicate Aghanim's Shard"
    );

    // SHOP-20 (3b): drain Observer Ward stock to 0, drop the wards so inventory has no stacking
    // ward slot, teleport away from shops, and fill all 6 stash slots.
    while srv
        .view_of(axe)
        .stock
        .iter()
        .any(|s| s.team == Team::Radiant && s.item == ItemId::OBSERVER_WARD && s.left > 0)
    {
        srv.hero(axe).buy(ItemId::OBSERVER_WARD);
    }
    let fountain_pos = srv.view(axe).pos;
    srv.hero(axe).drop_item(ItemId::OBSERVER_WARD, fountain_pos);
    srv.wait_until(secs(1.0), "Observer Wards dropped from bag", |s| {
        !s.view(axe).has_item(ItemId::OBSERVER_WARD)
    });
    let away = Vec2::from_ints(8000, 5000);
    let courier = srv.courier_unit(axe);
    srv.hero(axe).at(away);
    srv.unit(courier).at(away);
    for _ in 0..6 {
        srv.hero(axe).buy(ItemId::IRON_BRANCH);
    }
    let avail_ward = purchase_availability(
        srv.view_of(axe).as_view(),
        srv.player(axe).as_view(),
        srv.session(axe).statics(),
        ItemId::OBSERVER_WARD,
    );
    assert_eq!(
        avail_ward,
        PurchaseAvailability::NoPlacement,
        "client purchase_availability must prioritize full stash NoPlacement before OutOfStock"
    );
}

#[test]
fn craft_neutral_legality_uses_observable_match_state_when_disabled() {
    let (srv, [axe]) = TestServer::builder()
        .no_creeps()
        .neutral_items(false)
        .seats([SeatSpec::radiant(HeroId::AXE)])
        .build();

    let order = Order::CraftNeutral {
        artifact: 0,
        enchantment: 0,
    };
    let verdict = srv.assert_exact_parity(axe, None, order, false);
    assert_ne!(
        verdict,
        Verdict::Unknown(UnknownReason::HiddenState),
        "Order::CraftNeutral with neutral_items disabled must be deterministically rejected"
    );
    assert!(matches!(verdict, Verdict::Illegal(_)));
}

#[test]
fn flying_courier_go_to_secret_shop_uses_740_hidden_offset() {
    let (srv, [axe]) = TestServer::builder()
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::AXE).level(5)])
        .build();

    let map = map_of(DOTA_ID);
    let radiant_secret = map
        .secret_shops
        .iter()
        .min_by_key(|shop| shop.pos.distance_squared(map.fountains[0]))
        .expect("Radiant secret shop")
        .pos;

    let issued = CourierCommand::GoToSecretShop
        .order(srv.session(axe))
        .expect("GoToSecretShop produces an order");
    let Order::Move {
        target: Target::Pos(dest),
    } = issued.order
    else {
        panic!("expected Order::Move to position, got {:?}", issued.order);
    };

    assert_eq!(
        dest - radiant_secret,
        Vec2 {
            x: Fixed::from_ratio(-31_423, 100),
            y: Fixed::from_ratio(10_024, 100),
        },
        "flying Radiant courier must target 7.42a hidden secret shop offset from {radiant_secret:?}"
    );
}

#[test]
fn ui_channel_stop_allows_casting_during_pugna_life_drain_and_preserves_held_order_on_mango() {
    // 1) ECON-13: Pugna Oblivion Savant allows casting other spells during Life Drain even with
    //    `channel_stops.channels == true`.
    let (mut srv, [pugna, victim]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::NETHER_BLAST, 1)
                .learn(AbilityId::DECREPIFY, 1)
                .learn(AbilityId::NETHER_WARD, 1)
                .learn(AbilityId::LIFE_DRAIN, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();

    srv.hero(pugna)
        .cast_on(AbilityId::LIFE_DRAIN, victim)
        .until_cast();
    assert!(
        srv.view(pugna)
            .channel
            .is_some_and(|ch| ch.ability == AbilityId::LIFE_DRAIN),
        "fixture: Pugna must be channeling Life Drain"
    );

    let (mut app, sent) = srv.ui_app(pugna);
    app.channel_stops = ChannelStops {
        teleport: false,
        channels: true,
    };
    let ward_slot = srv
        .view(pugna)
        .abilities
        .iter()
        .position(|ab| ab.id == AbilityId::NETHER_WARD)
        .expect("Nether Ward slot");
    let cast_ward = Order::Cast {
        slot: AbilitySlot(u8::try_from(ward_slot).expect("slot fits u8")),
        target: Target::Pos(ARENA_WEST + Vec2::from_ints(120, 0)),
    };
    app.send_order(cast_ward);
    assert!(
        sent.borrow()
            .iter()
            .any(|msg| matches!(msg, ClientMsg::Order { order, .. } if *order == cast_ward)),
        "client channel_stop must send Nether Ward immediately during Pugna Life Drain"
    );

    // 2) Casting an ignores_channel item (Enchanted Mango) during an active channel (Crystal
    //    Maiden Freezing Field) must not wipe the held post-channel Move order.
    let mango = item_by_key("item_enchanted_mango").expect("item_enchanted_mango");
    let (mut srv2, [cm, _target]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::FREEZING_FIELD, 1)
                .item(mango),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();

    srv2.hero(cm).cast(AbilityId::FREEZING_FIELD).until_cast();
    assert!(
        srv2.view(cm)
            .channel
            .is_some_and(|ch| ch.ability == AbilityId::FREEZING_FIELD),
        "fixture: Crystal Maiden must be channeling Freezing Field"
    );

    let (mut app2, sent2) = srv2.ui_app(cm);
    app2.channel_stops = ChannelStops {
        teleport: true,
        channels: true,
    };
    let move_order = Order::Move {
        target: Target::Pos(ARENA_WEST + Vec2::from_ints(300, 0)),
    };
    app2.send_order(move_order);
    assert!(
        sent2.borrow().is_empty(),
        "fixture: Move must be held while Freezing Field channel is active"
    );

    let mango_slot = srv2
        .view(cm)
        .items
        .iter()
        .position(|it| it.as_ref().is_some_and(|i| i.id == mango))
        .expect("Mango slot");
    app2.send_order(Order::Use {
        slot: ItemSlot(u8::try_from(mango_slot).expect("slot fits u8")),
        target: Target::None,
    });
    assert_eq!(
        sent2.borrow().len(),
        1,
        "Enchanted Mango (ignores_channel) must send immediately during Freezing Field"
    );

    srv2.hero(cm).stop();
    srv2.wait_until(secs(1.0), "Freezing Field channel ends", |s| {
        s.view(cm).channel.is_none()
    });
    srv2.push_snapshot_to_app(cm, &mut app2);
    let orders: Vec<Order> = sent2
        .borrow()
        .iter()
        .filter_map(|msg| match msg {
            ClientMsg::Order { order, .. } => Some(*order),
            _ => None,
        })
        .collect();
    assert!(
        orders.contains(&move_order),
        "ignores_channel Mango during channel must not wipe held post-channel Move; sent={orders:?}"
    );
}

#[test]
fn ui_double_tap_blink_self_casts_toward_fountain_and_enemy_or_backpack_items_never_do() {
    let orchid = item_by_key("item_orchid").expect("item_orchid");
    let dagon = item_by_key("item_dagon").expect("item_dagon");
    let (mut srv, [am]) = TestServer::builder()
        .no_creeps()
        .with_replay_parity()
        .seats([SeatSpec::radiant(HeroId::ANTIMAGE)
            .at(Vec2::from_ints(8000, 5000))
            .level(6)
            .learn(AbilityId::ANTIMAGE_BLINK, 1)
            .item(ItemId::SWIFT_BLINK)
            .item(ItemId::OVERWHELMING_BLINK)
            .item(ItemId::BLINK_DAGGER)
            .item(orchid)
            .item(dagon)
            .item(ItemId::IRON_BRANCH)
            .item(ItemId::ELDWURMS_EDDA)])
        .build();

    // Eldwurm's Edda cannot be swapped into backpack (ItemRestricted); verify backpack slot 6
    // with a usable active item (and when Edda is given with full bag it stays out of backpack
    // or lands in backpack if allowed by handout).
    let edda_slot = srv
        .view(am)
        .items
        .iter()
        .position(|it| it.as_ref().is_some_and(|i| i.id == ItemId::ELDWURMS_EDDA));
    if edda_slot != Some(6) {
        // Fill backpack slot 6 with a backpackable usable item (Iron Branch) and verify Edda
        // cannot be moved into backpack at all.
        srv.hero(am).move_item_to(ItemId::IRON_BRANCH, ItemSlot(6));
    }

    let (mut app, _) = srv.ui_app(am);
    let radiant_fountain = bota_core::fountain_pos(map_of(DOTA_ID), Team::Radiant);
    let hero = srv.view(am);
    let find_item_slot = |id: ItemId| -> u8 {
        u8::try_from(
            hero.items
                .iter()
                .position(|it| it.as_ref().is_some_and(|i| i.id == id))
                .expect("item present"),
        )
        .expect("slot fits u8")
    };

    for blink_item in [
        ItemId::SWIFT_BLINK,
        ItemId::OVERWHELMING_BLINK,
        ItemId::BLINK_DAGGER,
    ] {
        let slot = find_item_slot(blink_item);
        app.aiming = Some(Slot::Item(slot));
        assert_eq!(
            press(&app, Slot::Item(slot), false),
            Press::Send(Order::Use {
                slot: ItemSlot(slot),
                target: Target::Pos(radiant_fountain),
            }),
            "double-tapping {blink_item:?} must self-cast toward Radiant fountain"
        );
    }

    let blink_ab_slot = u8::try_from(
        hero.abilities
            .iter()
            .position(|ab| ab.id == AbilityId::ANTIMAGE_BLINK)
            .expect("Anti-Mage Blink slot"),
    )
    .expect("slot fits u8");
    app.aiming = Some(Slot::Ability(blink_ab_slot));
    assert_eq!(
        press(&app, Slot::Ability(blink_ab_slot), false),
        Press::Send(Order::Cast {
            slot: AbilitySlot(blink_ab_slot),
            target: Target::Pos(radiant_fountain),
        }),
        "double-tapping Anti-Mage Blink must self-cast toward Radiant fountain"
    );

    for enemy_item in [orchid, dagon] {
        let slot = find_item_slot(enemy_item);
        app.aiming = Some(Slot::Item(slot));
        assert_eq!(
            press(&app, Slot::Item(slot), false),
            Press::Nothing,
            "double-tapping enemy-only {enemy_item:?} must not self-target the hero"
        );
    }

    app.aiming = None;
    assert_eq!(
        press(&app, Slot::Item(6), false),
        Press::Nothing,
        "item in backpack slot 6 is unusable and must not enter aim"
    );
}

#[test]
fn play_holds_back_explicit_dead_hero_orders_and_ui_allows_dead_stash_disassemble() {
    let (mut srv, [sf]) = TestServer::builder()
        .no_creeps()
        .with_replay_parity()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .at(Vec2::from_ints(8000, 5000))
            .gold(5000)])
        .build();

    // Buy a Bracer into stash while away from shop so stash slot 0 holds a freshly assembled
    // disassemblable item (10-second disassembly window).
    srv.hero(sf).buy(ItemId::BRACER);
    let hero_id = srv.view(sf).id;

    // Kill hero so `units` has no living hero while `player.unit` retains hero_id and stash holds Arcane Boots.
    srv.hero(sf).suicide();
    srv.wait_for_death(sf, secs(2.0));

    // 1) S03-34: `play` must hold back explicit-unit Move orders targeting the dead hero.
    let mut transport = ScriptedTransport {
        inbound: VecDeque::from([
            srv.match_start_msg(),
            ServerMsg::Snapshot {
                view: srv.view_of(sf).as_view().clone(),
            },
            ServerMsg::Events {
                tick: srv.view_of(sf).tick,
                events: Vec::new(),
            },
            ServerMsg::MatchOver {
                winner: Team::Radiant,
                stats: MatchStats {
                    duration: srv.view_of(sf).tick,
                    leaves: Vec::new(),
                    slots: Vec::new(),
                },
            },
        ]),
        outbound: Vec::new(),
    };
    let seated = Seated {
        player: PlayerId(1),
        slot: SlotId(0),
        tick_rate: srv.session(sf).statics().metadata().tick_rate,
        mode: TickMode::Lockstep,
        hero: Some(HeroId::SHADOW_FIEND),
    };
    let outcome = play(&mut transport, seated, &mut (), |_| {
        [IssuedOrder {
            unit: Some(hero_id),
            order: Order::Move {
                target: Target::Pos(Vec2::from_ints(8100, 5000)),
            },
            queue: false,
        }]
    })
    .expect("play completes");

    let sent_moves = transport
        .outbound
        .iter()
        .filter(|msg| {
            matches!(
                msg,
                ClientMsg::Order {
                    order: Order::Move { .. },
                    ..
                }
            )
        })
        .count();
    assert_eq!(sent_moves, 0, "dead hero explicit Move must be held back");
    assert_eq!(
        outcome.unsent_while_dead, 1,
        "dead hero explicit Move must increment unsent_while_dead"
    );

    // 2) UI selecting the dead hero must NOT drop stash Disassemble intents.
    let (mut app, sent) = srv.ui_app(sf);
    app.act(Intent::SelectHero);
    let stash_slot = BAG_SLOTS;
    assert!(
        app.can_disassemble(stash_slot),
        "fixture: dead hero's stash Arcane Boots must be disassemblable"
    );
    app.act(Intent::Disassemble(stash_slot));
    assert!(
        sent.borrow().iter().any(|msg| matches!(
            msg,
            ClientMsg::Order {
                order: Order::Disassemble { slot },
                ..
            } if *slot == ItemSlot(stash_slot)
        )),
        "selecting the dead hero must not drop stash Disassemble intent"
    );
}

#[test]
fn bot_actions_tracks_queued_ability_without_false_completion_and_tracks_neutral_slot_use() {
    // 1) Shadow Fiend queuing Raze Mid while Raze Near is mid-cast windup must not prematurely finish.
    let (mut srv, [sf]) = TestServer::builder()
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .at(ARENA_WEST)
            .level(3)
            .learn(AbilityId::RAZE_NEAR, 1)])
        .build();

    let sf_id = srv.view(sf).id;
    let raze_near_slot = u8::try_from(
        srv.view(sf)
            .abilities
            .iter()
            .position(|ab| ab.id == AbilityId::RAZE_NEAR)
            .expect("Raze Near slot"),
    )
    .expect("slot fits u8");
    let raze_mid_slot = u8::try_from(
        srv.view(sf)
            .abilities
            .iter()
            .position(|ab| ab.id == AbilityId::RAZE_MID)
            .expect("Raze Mid slot"),
    )
    .expect("slot fits u8");

    // Start casting Raze Near so unit.cast holds RAZE_NEAR windup (~0.55s).
    srv.hero(sf).order(Order::Cast {
        slot: AbilitySlot(raze_near_slot),
        target: Target::None,
    });
    assert!(
        srv.view(sf)
            .cast
            .is_some_and(|c| c.ability == Some(AbilityId::RAZE_NEAR)),
        "fixture: Shadow Fiend must be in Raze Near cast windup"
    );

    let mut actions = BotActions::default();
    actions.bind(Some(sf_id));
    let queued = BotAction {
        kind: BotActionType::UseAbility,
        order: Order::Cast {
            slot: AbilitySlot(raze_mid_slot),
            target: Target::None,
        },
        once: false,
        effect: Some(BotActionEffect::Ability(AbilityId::RAZE_MID)),
    };
    actions
        .request(queued, BotActionMode::Queue)
        .expect("queue Raze Mid");

    let emitted = actions.update(srv.session(sf));
    assert_eq!(emitted, Some(queued.order), "queued Raze Mid starts");
    assert_eq!(actions.current_type(), BotActionType::UseAbility);

    // Advance briefly while RAZE_NEAR is still winding up; RAZE_MID has not begun.
    srv.advance(ms(50));
    assert!(
        srv.view(sf)
            .cast
            .is_some_and(|c| c.ability == Some(AbilityId::RAZE_NEAR)),
        "fixture: RAZE_NEAR still winding up"
    );
    let _ = actions.update(srv.session(sf));
    assert_eq!(
        actions.current_type(),
        BotActionType::UseAbility,
        "RAZE_MID must not complete prematurely from unrelated ongoing RAZE_NEAR cast"
    );

    // 2) S09-44: BotAction::ordinary + BotActions tracking real crafted ItemSlot::NEUTRAL activation.
    let artifact = item_by_key("item_metamorphic_mandible").expect("item_metamorphic_mandible");
    let tier = neutral_tier_of(artifact).expect("neutral tier for metamorphic mandible");
    let key = master_key_for_neutral(0, HeroId::AXE, 7, tier, artifact, None, false);
    let (mut srv2, [axe]) = TestServer::builder()
        .no_creeps()
        .neutral_items(true)
        .seed(7)
        .master_key(key)
        .seats([SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST)])
        .build();
    srv2.hero(axe)
        .craft_neutral_item(tier, artifact, None, false);

    let axe_id = srv2.view(axe).id;
    let order = Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: Target::None,
    };
    let action =
        BotAction::ordinary(order, srv2.view(axe).as_view()).expect("ordinary neutral use");
    assert_eq!(
        action.effect,
        Some(BotActionEffect::Item(artifact)),
        "BotAction::ordinary(ItemSlot::NEUTRAL) must resolve unit.neutral artifact"
    );

    let mut neutral_actions = BotActions::default();
    neutral_actions.bind(Some(axe_id));
    neutral_actions
        .request(action, BotActionMode::Replace)
        .expect("enqueue neutral activation");
    assert_eq!(neutral_actions.start_ready(srv2.session(axe)), Some(order));

    // Execute the neutral activation over the wire and feed live session to BotActions.
    srv2.step_issued(
        axe,
        &[IssuedOrder {
            unit: None,
            order,
            queue: false,
        }],
    );
    assert_eq!(
        neutral_actions.update(srv2.session(axe)),
        None,
        "observed neutral artifact activation must complete cleanly without a cancel order"
    );
    assert_eq!(
        neutral_actions.current_type(),
        BotActionType::Idle,
        "BotActions must return to Idle once neutral activation is observed"
    );
}

#[test]
fn fogged_watcher_does_not_leak_lamp_modifiers_in_live_stateless_and_replay_team_projection() {
    let (mut srv, [radiant, dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .with_replay_parity()
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
        .build();

    // Advance past horn so Watchers are active; find two Radiant-side Watchers via spectator view
    // that are far from Dire fountain (fogged to Dire).
    srv.start_game();
    srv.advance(secs(1.0));
    let dire_pos = srv.view(dire).pos;
    let mut watchers: Vec<_> = srv
        .full_view()
        .units()
        .filter(|u| u.kind == UnitKind::Watcher)
        .map(|u| (u.id, u.pos))
        .collect();
    watchers.sort_by_key(|(_, p)| std::cmp::Reverse(p.distance_squared(dire_pos)));
    assert!(
        watchers.len() >= 2,
        "fixture: Dota map must have at least 2 Watchers"
    );
    let (w1_id, w1_pos) = watchers[0];
    let (_w2_id, w2_pos) = watchers[1];

    let mark = srv.checkpoint();
    // Have Radiant capture w1 so w1 carries VISION_GRANT and is lit for Radiant, while w2 stays off.
    srv.hero(radiant)
        .at(w1_pos + Vec2::from_ints(80, 0))
        .clear_modifiers(radiant);
    let w1_rad = srv
        .find_unit(radiant, |u| u.kind == UnitKind::Watcher && u.pos == w1_pos)
        .expect("Radiant sees w1");
    let w1_rad_id = srv.unit_view(w1_rad).id;
    srv.hero(radiant).order(Order::Move {
        target: Target::Unit(w1_rad_id),
    });
    srv.wait_until(secs(4.0), "Radiant captures Watcher w1", |s| {
        s.full_view()
            .unit(w1_id)
            .is_some_and(|w| w.lit_for == Some(Team::Radiant))
    });

    // Confirm spectator sees VISION_GRANT on captured w1 and w2 is unlit/fogged to Dire.
    let spec_w1 = srv.full_view().unit(w1_id).expect("spectator w1");
    assert_eq!(spec_w1.lit_for, Some(Team::Radiant));
    assert!(
        spec_w1.has_effect(EffectId::VISION_GRANT),
        "fixture: spectator sees VISION_GRANT on captured Watcher"
    );

    let check_dire_view = |label: &str, view: &bota_proto::WorldView| {
        for pos in [w1_pos, w2_pos] {
            let w = view
                .units
                .iter()
                .find(|u| u.kind == UnitKind::Watcher && u.pos == pos)
                .unwrap_or_else(|| panic!("{label}: watcher at {pos:?} stays in map layout"));
            assert_eq!(w.lit_for, None, "{label}: fogged watcher lit_for redacted");
            assert_eq!(
                w.objective_ready, None,
                "{label}: fogged watcher objective_ready redacted"
            );
            let effects: Vec<_> = w.effects.iter().map(|e| e.id).collect();
            assert!(
                !effects.contains(&EffectId::VISION_GRANT)
                    && !effects.contains(&EffectId::LAMP_OFF),
                "{label}: fogged watcher leaked lamp modifiers: {effects:?}"
            );
        }
    };

    // 1) Live Dire fog-filtered view.
    check_dire_view("live Dire view", srv.view_of(dire).as_view());

    // 2) Stateless `project_view_for_team` on the full spectator snapshot.
    let stateless_dire = project_view_for_team(srv.full_view().as_view(), Team::Dire, None);
    check_dire_view("stateless project_view_for_team", &stateless_dire);

    // 3) Stateful `TeamProjector` across the recorded replay stream.
    srv.assert_replay_parity_since(Team::Dire, mark);
    let projected = srv.project_replay_views(Team::Dire);
    let latest_projected = projected
        .values()
        .last()
        .expect("at least one projected Dire snapshot");
    check_dire_view("stateful TeamProjector replay", latest_projected);
}
