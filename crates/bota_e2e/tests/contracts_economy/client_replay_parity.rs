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
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, neutral_tier_of, secs};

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
    let (mut srv2, [axe]) = TestServer::builder()
        .no_creeps()
        .neutral_items(true)
        .seed(7)
        .seats([SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST)])
        .build();
    srv2.hero(axe).equip_neutral(tier, artifact, None, false);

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

    // Confirm spectator and lighting team both see VISION_GRANT on captured w1 and w2 is unlit/fogged to Dire.
    let spec_w1 = srv.full_view().unit(w1_id).expect("spectator w1");
    assert_eq!(spec_w1.lit_for, Some(Team::Radiant));
    assert!(
        spec_w1.has_effect(EffectId::VISION_GRANT),
        "fixture: spectator sees VISION_GRANT on captured Watcher"
    );
    assert!(
        srv.unit_view(w1_rad).has_effect(EffectId::VISION_GRANT),
        "lighting team sees VISION_GRANT on captured Watcher in its own live view"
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

#[test]
fn team_replay_preserves_fogged_killer_bounty_and_roshan_courier_kill() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 4. Team replay keeps public kill credit + bounty for fogged killer (Zeus Ult).
    {
        let (mut sz, [zeus, axez]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(false)
            .with_replay_parity()
            .seats([
                SeatSpec::radiant(HeroId::ZEUS).learn(Ab::THUNDERGODS_WRATH, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA),
            ])
            .build();
        sz.hero(axez).set_pools(10, 100);
        assert!(sz.try_seen_hero(axez, zeus).is_none(), "Zeus is in fog");
        let axe_id = sz.view(axez).id;
        let mz = sz.checkpoint();
        sz.hero(zeus).cast(Ab::THUNDERGODS_WRATH).until_cast();
        sz.wait_until(secs(1.5), "Zeus ult kills Axe", |s| {
            s.events_for(axez)
                .since(mz)
                .all()
                .any(|e| matches!(e.kind, EventKind::Died { unit, .. } if unit == axe_id))
        });
        let live = sz
            .events_for(axez)
            .since(mz)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Died {
                    unit,
                    killer,
                    bounty,
                    ..
                } if unit == axe_id => Some((killer.is_some(), bounty)),
                _ => None,
            })
            .expect("live death");
        assert!(live.0 && live.1.is_some_and(|g| g > 0));
        let replay = sz
            .project_replay_events(Team::Dire)
            .into_iter()
            .find_map(|e| match e.kind {
                EventKind::Died { killer, bounty, .. } => Some((killer.is_some(), bounty)),
                _ => None,
            });
        assert_eq!(
            replay,
            Some(live),
            "Dire replay matches live kill credit & bounty"
        );
    }

    // 5. Team replay announces fogged courier killed by Roshan (killer: None).
    {
        let (mut sr, [lich, axer]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(false)
            .with_replay_parity()
            .seats([SeatSpec::radiant(HeroId::LICH), SeatSpec::dire(HeroId::AXE)])
            .build();
        sr.start_game();
        let courier = sr.require_unit(lich, |u| {
            u.kind == UnitKind::Courier && u.owner == Some(SlotId(0))
        });
        sr.unit(courier)
            .at(bota_core::ROSHAN_DAY_PIT + Vec2::from_ints(100, 0))
            .stop();
        assert!(
            sr.view_of(axer)
                .units()
                .all(|u| !(u.team == Team::Radiant && u.kind == UnitKind::Courier))
        );
        sr.wait_until(secs(6.5), "Roshan kills Radiant courier", |s| {
            s.player(lich).courier_respawn_left.is_some()
        });
        assert!(
            sr.events_for(axer)
                .all()
                .any(|e| matches!(e.kind, EventKind::Died { killer: None, .. }))
        );
        assert!(
            sr.project_replay_events(Team::Dire)
                .into_iter()
                .any(|e| matches!(e.kind, EventKind::Died { killer: None, .. }))
        );
    }
}

#[test]
fn team_replay_preserves_visible_ground_item_attack_target() {
    use bota_core::item_by_key;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Target;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 4. Team playback preserves visible ground item target of ranged attack.
    let blades = item_by_key("item_blades_of_attack").expect("blades");
    let (mut sr, [lr, axer]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LUNA).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)).item(blades),
        ])
        .build();
    sr.hero(axer).drop_item(blades, Target::None);
    sr.wait_until(secs(0.5), "Blades visible as loot", |s| {
        s.view_of(lr).loot.iter().any(|l| l.item == blades)
    });
    let ground_id = sr
        .view_of(lr)
        .loot
        .iter()
        .find(|l| l.item == blades)
        .expect("loot")
        .id;
    let ml = sr.checkpoint();
    sr.hero(lr).attack(ground_id);
    sr.wait_until(secs(1.5), "Luna launches attack at ground Blades", |s| {
        let lid = s.view(lr).id;
        s.events_for(lr).since(ml).all().any(|e| matches!(
            e.kind,
            EventKind::AttackLaunched { attacker, target: Some(t) } if attacker == lid && t == ground_id
        ))
    });
    let launch_time = sr
        .events_for(lr)
        .since(ml)
        .all()
        .find_map(|e| match e.kind {
            EventKind::AttackLaunched {
                target: Some(t), ..
            } if t == ground_id => Some(e.time),
            _ => None,
        })
        .expect("launch time");
    let views = sr.project_replay_views(Team::Radiant);
    let expected_loot = views
        .get(&launch_time)
        .expect("snapshot at launch time")
        .loot
        .iter()
        .find(|l| l.item == blades)
        .expect("loot in replay")
        .id;
    let replayed_target = sr
        .project_replay_events(Team::Radiant)
        .into_iter()
        .find_map(|e| match e.kind {
            EventKind::AttackLaunched { target, .. } if e.time == launch_time => Some(target),
            _ => None,
        });
    assert_eq!(replayed_target, Some(Some(expected_loot)));
}

#[test]
fn replay_metadata_counts_hero_damage_on_minute_boundary() {
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_replay::meta;
    use bota_replay::meta::MetaRecord;
    use bota_replay::meta::stat;
    use bota_replay::reader::meta_of_replay;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    use std::io::Cursor;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 4. Replay metadata counts hero damage landing on the 1:00 minute boundary.
    let (mut sm, [tiny, axem]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA)
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
        ])
        .build();
    sm.start_game();
    // Face Tiny east toward Axe before calibrating Dagon lead time.
    sm.hero(tiny).move_to(arena_east(20));
    sm.advance(ms(300));
    sm.hero(tiny).at(ARENA).stop();
    let m_c1 = sm.checkpoint();
    let t_use1 = sm.game_time();
    sm.hero(tiny).use_item_on(ItemId::DAGON, axem).until_cast();
    let dmg1 = sm
        .events_for(tiny)
        .since(m_c1)
        .damaged(axem)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];
    let hit1_time = sm
        .events_for(tiny)
        .since(m_c1)
        .all()
        .find_map(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Item(ItemId::DAGON)),
                    ..
                }
            )
            .then_some(e.time)
        })
        .expect("first Dagon hit");
    let lead = hit1_time.saturating_sub(t_use1);
    sm.hero(tiny).refresh_hero(true, true);
    sm.hero(axem).refresh_hero(true, true);
    sm.set_game_time(59);
    // Advance until exactly `lead` before 60s so Dagon lands right on the 1:00 minute boundary.
    let target_wait = secs(1.0).saturating_sub(lead);
    if !target_wait.is_zero() {
        sm.advance(target_wait);
    }
    let m_c2 = sm.checkpoint();
    sm.hero(tiny).use_item_on(ItemId::DAGON, axem).until_cast();
    sm.advance(ms(400));
    assert_eq!(sm.clock_secs(), 60, "second Dagon landed at 1:00");
    let dmg2 = sm
        .events_for(tiny)
        .since(m_c2)
        .damaged(axem)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];
    let meta_bytes = meta_of_replay(Cursor::new(sm.replay_bytes())).expect("meta");
    let decoded = meta::decode(meta_bytes.bytes()).expect("decode meta");
    let minute_sample = decoded
        .records
        .iter()
        .filter_map(|r| match r {
            MetaRecord::Sample {
                tick,
                slot: 0,
                stats,
            } => stats
                .iter()
                .find(|(id, _)| *id == stat::HERO_DAMAGE)
                .map(|(_, v)| (*tick, *v)),
            _ => None,
        })
        .max_by_key(|(tick, _)| *tick)
        .map(|(_, v)| v);
    assert_eq!(
        minute_sample,
        Some(i64::from(dmg1 + dmg2)),
        "1:00 metadata sample includes Dagon damage on the minute boundary"
    );
}

#[test]
fn travelling_spell_projectiles_are_published_in_snapshots_and_replay() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ReplayRecord;
    use bota_proto::ServerMsg;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_proto::WorldView;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    for (hero, ability) in [
        (HeroId::PUCK, AbilityId::ILLUSORY_ORB),
        (HeroId::RATTLETRAP, AbilityId::ROCKET_FLARE),
        (HeroId::QUEEN_OF_PAIN, AbilityId::SONIC_WAVE),
    ] {
        let (mut s, [caster, axe]) = TestServer::builder()
            .arena_defaults()
            .with_replay_parity()
            .seats([
                SeatSpec::radiant(hero).at(ARENA_WEST).learn(ability, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(650, 0)),
            ])
            .build();
        let aim = s.view(axe).pos;
        let mark = s.checkpoint();
        if hero == HeroId::PUCK {
            let caster_pos = s.view(caster).pos;
            s.hero(caster)
                .cast_vector(ability, aim, aim + (aim - caster_pos));
        } else {
            s.hero(caster).cast_on(ability, aim);
        }
        let in_flight = |v: &WorldView| {
            v.projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(ability)))
        };
        let mut live = in_flight(&s.view_of(caster));
        for _ in 0..60 {
            s.advance(ms(34));
            live |= in_flight(&s.view_of(caster));
        }
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_ability(ability)
            .assert_any();
        let team_replay = s
            .project_replay_views(Team::Radiant)
            .values()
            .any(in_flight);
        let full_replay = s.replay_records().iter().any(
            |rec| matches!(rec, ReplayRecord::Msg(ServerMsg::Snapshot { view }) if in_flight(view)),
        );
        assert!(
            live && full_replay && team_replay,
            "{ability:?}: live={live}, full={full_replay}, team={team_replay}"
        );
    }
}

#[test]
fn enemy_fog_withholds_ground_aimed_flights_live_and_in_the_replay() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_proto::WorldView;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    for (hero, ability) in [
        (HeroId::BATRIDER, AbilityId::FLAMEBREAK),
        (HeroId::DEATH_PROPHET, AbilityId::SILENCE),
        (HeroId::DROW_RANGER, AbilityId::GUST),
        (HeroId::RATTLETRAP, AbilityId::HOOKSHOT),
    ] {
        let (mut s, [caster, foe]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .with_replay_parity()
            .seats([
                SeatSpec::radiant(hero).at(ARENA_WEST).learn(ability, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(0, 3500)),
            ])
            .build();
        s.hero(caster)
            .cast_on(ability, ARENA_WEST + Vec2::from_ints(600, 0));
        s.advance(secs(0.5));
        let in_flight = |v: &WorldView| {
            v.projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(ability)))
        };
        assert!(s.history(caster).iter().any(in_flight));
        assert!(!s.history(foe).iter().any(in_flight));
        let dire_views = s.project_replay_views(Team::Dire);
        assert!(
            dire_views.values().all(|v| !in_flight(v)),
            "{ability:?} must be withheld in Dire replay"
        );
    }
}

#[test]
fn flamebreak_flight_is_visible_live_and_in_replay() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ReplayRecord;
    use bota_proto::ServerMsg;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_proto::WorldView;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    fn assert_published_flight(
        caster_hero: HeroId,
        ability: AbilityId,
        arrived: impl Fn(&TestServer, SeatHandle) -> bool,
    ) {
        let (mut s, [caster, axe]) = TestServer::builder()
            .arena_defaults()
            .with_replay_parity()
            .seats([
                SeatSpec::radiant(caster_hero)
                    .at(ARENA_WEST)
                    .learn(ability, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(0, 700)),
            ])
            .build();
        let aim = s.view(axe).pos;
        let in_flight = |v: &WorldView| {
            v.projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(ability)))
        };
        s.hero(caster).cast_on(ability, aim);
        let mut live = false;
        for _ in 0..60 {
            if arrived(&s, axe) {
                break;
            }
            live |= in_flight(&s.view_of(caster));
            s.advance(ms(34));
        }
        assert!(arrived(&s, axe), "{ability:?} hit enemy at aim point");
        let impact_time = s.game_time();
        let team_views = s.project_replay_views(Team::Radiant);
        let team_replay = team_views
            .iter()
            .take_while(|&(&t, _)| t < impact_time)
            .any(|(_, v)| in_flight(v));
        let full_replay = s.replay_records().iter().any(
            |rec| matches!(rec, ReplayRecord::Msg(ServerMsg::Snapshot { view }) if in_flight(view)),
        );
        assert!(
            live && full_replay && team_replay,
            "{ability:?} in-flight: live={live}, full_replay={full_replay}, team_replay={team_replay}"
        );
    }

    assert_published_flight(HeroId::BATRIDER, AbilityId::FLAMEBREAK, |s, axe| {
        s.events_for(axe)
            .damaged(axe)
            .by_ability(AbilityId::FLAMEBREAK)
            .any()
    });
}

#[test]
fn gust_flight_is_visible_live_and_in_replay() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ReplayRecord;
    use bota_proto::ServerMsg;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_proto::WorldView;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    fn assert_published_flight(
        caster_hero: HeroId,
        ability: AbilityId,
        arrived: impl Fn(&TestServer, SeatHandle) -> bool,
    ) {
        let (mut s, [caster, axe]) = TestServer::builder()
            .arena_defaults()
            .with_replay_parity()
            .seats([
                SeatSpec::radiant(caster_hero)
                    .at(ARENA_WEST)
                    .learn(ability, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(0, 700)),
            ])
            .build();
        let aim = s.view(axe).pos;
        let in_flight = |v: &WorldView| {
            v.projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(ability)))
        };
        s.hero(caster).cast_on(ability, aim);
        let mut live = false;
        for _ in 0..60 {
            if arrived(&s, axe) {
                break;
            }
            live |= in_flight(&s.view_of(caster));
            s.advance(ms(34));
        }
        assert!(arrived(&s, axe), "{ability:?} hit enemy at aim point");
        let impact_time = s.game_time();
        let team_views = s.project_replay_views(Team::Radiant);
        let team_replay = team_views
            .iter()
            .take_while(|&(&t, _)| t < impact_time)
            .any(|(_, v)| in_flight(v));
        let full_replay = s.replay_records().iter().any(
            |rec| matches!(rec, ReplayRecord::Msg(ServerMsg::Snapshot { view }) if in_flight(view)),
        );
        assert!(
            live && full_replay && team_replay,
            "{ability:?} in-flight: live={live}, full_replay={full_replay}, team_replay={team_replay}"
        );
    }

    assert_published_flight(HeroId::DROW_RANGER, AbilityId::GUST, |s, axe| {
        s.view(axe).has_effect(EffectId::GUST_SILENCE)
    });
}

#[test]
fn hookshot_flight_is_visible_live_and_in_replay() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ReplayRecord;
    use bota_proto::ServerMsg;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_proto::WorldView;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    fn assert_published_flight(
        caster_hero: HeroId,
        ability: AbilityId,
        arrived: impl Fn(&TestServer, SeatHandle) -> bool,
    ) {
        let (mut s, [caster, axe]) = TestServer::builder()
            .arena_defaults()
            .with_replay_parity()
            .seats([
                SeatSpec::radiant(caster_hero)
                    .at(ARENA_WEST)
                    .learn(ability, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(0, 700)),
            ])
            .build();
        let aim = s.view(axe).pos;
        let in_flight = |v: &WorldView| {
            v.projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(ability)))
        };
        s.hero(caster).cast_on(ability, aim);
        let mut live = false;
        for _ in 0..60 {
            if arrived(&s, axe) {
                break;
            }
            live |= in_flight(&s.view_of(caster));
            s.advance(ms(34));
        }
        assert!(arrived(&s, axe), "{ability:?} hit enemy at aim point");
        let impact_time = s.game_time();
        let team_views = s.project_replay_views(Team::Radiant);
        let team_replay = team_views
            .iter()
            .take_while(|&(&t, _)| t < impact_time)
            .any(|(_, v)| in_flight(v));
        let full_replay = s.replay_records().iter().any(
            |rec| matches!(rec, ReplayRecord::Msg(ServerMsg::Snapshot { view }) if in_flight(view)),
        );
        assert!(
            live && full_replay && team_replay,
            "{ability:?} in-flight: live={live}, full_replay={full_replay}, team_replay={team_replay}"
        );
    }

    assert_published_flight(HeroId::RATTLETRAP, AbilityId::HOOKSHOT, |s, axe| {
        s.events_for(axe)
            .damaged(axe)
            .by_ability(AbilityId::HOOKSHOT)
            .any()
    });
}

#[test]
fn team_replay_learns_a_felled_rooted_tree_from_a_visible_covered_cell() {
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let at = Vec2::from_ints(1600, 5376);
    let (mut s, [axe, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN)
                .at(at + Vec2::from_ints(104, 0))
                .item("item_tango"),
        ])
        .build();
    s.hero(sven)
        .use_item_on("item_tango", at)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.5));
    let tree_idx = *s
        .view_of(sven)
        .felled_trees
        .first()
        .expect("Sven felled the selected tree");
    assert!(s.view_of(axe).felled_trees.contains(&tree_idx));
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.felled_trees.contains(&tree_idx));
}

#[test]
fn replay_team_projector_matches_live_ground_zone_ordering() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let run = |dire_delay: std::time::Duration| {
        let (mut s, [rad, dire]) = TestServer::builder()
            .arena_defaults()
            .with_replay_parity()
            .seats([
                SeatSpec::radiant(HeroId::ALCHEMIST)
                    .at(ARENA_WEST)
                    .learn(AbilityId::ACID_SPRAY, 1),
                SeatSpec::dire(HeroId::ALCHEMIST)
                    .at(east(ARENA_WEST, 400))
                    .learn(AbilityId::ACID_SPRAY, 1),
            ])
            .build();
        s.hero(rad)
            .cast_on(AbilityId::ACID_SPRAY, east(ARENA_WEST, 100));
        s.advance(dire_delay);
        s.hero(dire)
            .cast_on(AbilityId::ACID_SPRAY, east(ARENA_WEST, 300));
        s.advance(secs(1.0).saturating_sub(dire_delay));
        assert_eq!(s.view_of(rad).ground_zones.len(), 2);
        let live_zones = s.view_of(rad).ground_zones.clone();
        s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.ground_zones.clone());
        live_zones
    };
    let early = run(ms(170));
    let late = run(ms(340));
    assert_eq!(early, late);
}

#[test]
fn replay_team_projector_preserves_orders_recorded_before_same_tick_snapshot() {
    use bota_core::item_by_key;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::ReplayRecord;
    use bota_proto::ServerMsg;
    use bota_proto::SlotId;
    use bota_proto::SlotOrder;
    use bota_proto::Target;
    use bota_proto::Team;
    use bota_replay::project::TeamProjector;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;

    let (mut s, [_axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 250)),
        ])
        .build();
    s.advance(ms(50));
    let records = s.replay_records();
    let start_info = records
        .iter()
        .find_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::MatchStart { info }) => Some(info.clone()),
            _ => None,
        })
        .expect("MatchStart in replay");
    let spec = records
        .iter()
        .rev()
        .find_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::Snapshot { view }) => Some(view.clone()),
            _ => None,
        })
        .expect("Snapshot in replay");
    let hero_raw = spec
        .players
        .iter()
        .find(|p| p.slot == SlotId(0))
        .and_then(|p| p.unit)
        .expect("radiant hero raw id");
    let move_ord = SlotOrder {
        slot: SlotId(0),
        unit: Some(hero_raw),
        order: Order::Move {
            target: Target::Pos(east(ARENA_WEST, 100)),
        },
        queue: false,
    };
    let buy = SlotOrder {
        slot: SlotId(0),
        unit: None,
        order: Order::Buy {
            item: item_by_key("item_boots").expect("Boots"),
        },
        queue: false,
    };
    let expected_tick = spec.tick;
    let mut projector = TeamProjector::new(Team::Radiant);
    let _ = projector.project_record(&ReplayRecord::Msg(ServerMsg::MatchStart {
        info: start_info,
    }));
    let mut out = Vec::new();
    for rec in [
        ReplayRecord::Orders {
            tick: expected_tick,
            orders: vec![move_ord, buy],
        },
        ReplayRecord::Msg(ServerMsg::Snapshot { view: spec }),
    ] {
        projector.project_record_into(&rec, &mut out);
    }
    projector.drain_buffered_orders(&mut out);

    let mut saw_snap = false;
    let mut projected = Vec::new();
    for msg in out {
        match msg {
            ServerMsg::Snapshot { view } if view.tick == expected_tick => saw_snap = true,
            ServerMsg::Orders { tick, orders } if tick == expected_tick => projected.extend(orders),
            _ => {}
        }
    }
    assert!(saw_snap);
    assert_eq!(projected.len(), 2);
    assert_eq!(projected[0].order, move_ord.order);
    assert!(projected[0].unit.is_some());
    assert_eq!(projected[1], buy);
}

#[test]
fn replay_planted_trees_preserve_live_sighting_order() {
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::ms;
    const OPEN_MID: Vec2 = Vec2::from_ints(8400, 8400);

    let (mut s, [axe, _sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(OPEN_MID),
            SeatSpec::dire(HeroId::SVEN).at(OPEN_MID + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.hero(axe).item("item_branches").item("item_branches");
    s.hero(axe)
        .use_item_on("item_branches", OPEN_MID + Vec2::from_ints(150, 0))
        .until_cast();
    s.advance(ms(500));
    s.hero(axe)
        .use_item_on("item_branches", OPEN_MID + Vec2::from_ints(-150, 0))
        .until_cast();
    s.advance(ms(500));
    let live = s.view_of(axe).planted_trees.clone();
    assert_eq!(live.len(), 2);
    assert!(live[0].x > live[1].x);
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.planted_trees.clone());
}

#[test]
fn replay_disguised_illusion_matches_live_attack_action_phase() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const OPEN_MID: Vec2 = Vec2::from_ints(8400, 8400);

    let (mut s, [axe, drow]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(OPEN_MID),
            SeatSpec::dire(HeroId::DROW_RANGER).at(OPEN_MID + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(OPEN_MID);
    s.hero(drow)
        .item("item_mask_of_madness")
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    s.advance(ms(270));
    s.hero(drow).use_item("item_mask_of_madness").until_cast();

    let illus = s.illusions_on_team(drow, Team::Dire);
    assert!(!illus.is_empty());
    s.hero(drow).stop();
    for ill in &illus {
        s.unit(*ill).attack(axe);
    }
    let mark = s.checkpoint();
    let mut saw_phase = false;
    for _ in 0..40 {
        s.advance(ms(33));
        if s.view_of(axe)
            .units
            .iter()
            .any(|u| u.team == Team::Dire && u.kind == UnitKind::Hero && u.action_phase.is_some())
        {
            saw_phase = true;
        }
    }
    assert!(
        saw_phase,
        "Radiant observed disguised illusion attack action_phase"
    );
    s.assert_replay_parity_since(Team::Radiant, mark);
}

#[test]
fn replay_events_preserve_dead_caster_source_and_inflictor_on_lingering_dot() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [axe, veno]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::VENOMANCER)
                .at(arena_east(300))
                .learn(AbilityId::VENOMOUS_GALE, 1),
        ])
        .build();
    s.hero(axe).root_self(secs(15.0)).disarm_self(secs(15.0));
    s.hero(veno)
        .cast_on(AbilityId::VENOMOUS_GALE, ARENA_WEST)
        .until_cast();
    s.wait_for_effect(axe, EffectId::VENOMANCER_VENOMOUS_GALE, secs(1.2));
    s.hero(axe).destroy(veno);
    s.advance(ms(100));
    let mark = s.checkpoint();
    s.wait_until(
        secs(3.5),
        "lingering Gale DoT ticks after Venomancer dies",
        |s| {
            s.events_for(axe).since(mark).all().any(|e| {
                matches!(
                    e.kind,
                    EventKind::Damaged {
                        source: Some(_),
                        inflictor: Some(Inflictor::Ability(AbilityId::VENOMOUS_GALE)),
                        ..
                    }
                )
            })
        },
    );
    let live_dot = s
        .events_for(axe)
        .since(mark)
        .all()
        .find(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    source: Some(_),
                    inflictor: Some(Inflictor::Ability(AbilityId::VENOMOUS_GALE)),
                    ..
                }
            )
        })
        .expect("live lingering Gale DoT")
        .clone();
    let replay_events = s.project_replay_events(Team::Radiant);
    assert!(
        replay_events.iter().any(|e| {
            e.time == live_dot.time
                && matches!(
                    e.kind,
                    EventKind::Damaged {
                        source: Some(_),
                        inflictor: Some(Inflictor::Ability(AbilityId::VENOMOUS_GALE)),
                        amount,
                        ..
                    } if matches!(live_dot.kind, EventKind::Damaged { amount: a, .. } if a == amount)
                )
        }),
        "TeamProjector must preserve dead caster source/inflictor on lingering DoT"
    );
}

#[test]
fn live_and_replay_team_views_agree_on_ground_zones_lit_by_essence_distiller_bottle() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [lina, alch]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::ALCHEMIST)
                .at(arena_east(250))
                .level(7)
                .learn(AbilityId::ACID_SPRAY, 4),
        ])
        .build();
    s.hero(lina).item("item_essence_distiller");
    s.hero(lina).destroy(alch);
    s.advance(ms(100));
    s.hero(alch).respawn();
    s.advance(ms(100));

    let bottle_spot = arena_east(500);
    s.hero(lina)
        .use_item_on("item_essence_distiller", bottle_spot)
        .until_cast();
    s.advance(ms(150));
    s.hero(lina).at(Vec2::from_ints(2000, 2000));
    s.hero(alch).at(bottle_spot + Vec2::from_ints(800, 0));
    s.advance(ms(150));
    s.hero(alch)
        .cast_on(AbilityId::ACID_SPRAY, bottle_spot)
        .until_cast();
    s.advance(secs(0.7));

    assert!(
        s.view_of(lina)
            .ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::ACID_SPRAY),
        "live Radiant view sees Dire Acid Spray lit by dormant Essence Distiller bottle"
    );
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| {
        v.ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::ACID_SPRAY)
    });
}

#[test]
fn replay_team_projector_leaks_scepter_max_level_and_diverges_from_live_view() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UpgradeKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;

    let (mut s, [inv, sven]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .learn(AbilityId::QUAS, 1),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(400)),
        ])
        .build();
    s.hero(inv)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 1);
    s.advance(ms(200));
    assert_eq!(s.view(inv).ability(AbilityId::QUAS).max_level, 9);
    let inv_id = s.entity_of(sven, inv).unwrap();
    let live_dire_max = s
        .view_of(sven)
        .unit(inv_id)
        .unwrap()
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::QUAS)
        .unwrap()
        .max_level;
    assert_eq!(live_dire_max, 8);
    s.assert_replay_view_matches_at_current(Team::Dire, |v| {
        v.units
            .iter()
            .find(|u| u.hero == Some(HeroId::INVOKER))
            .unwrap()
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::QUAS)
            .unwrap()
            .max_level
    });
}

/// S10-08: `EventKind::ItemProc` scrubs disguised real-hero carrier to `None` live and in replay.
#[test]
fn item_proc_does_not_leak_real_hero_among_illusions_and_matches_replay() {
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::ServerMsg;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_replay::project::TeamProjector;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [lion, axe]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .learn(AbilityId::HEX, 1)
                .item("item_manta")
                .item("item_phylactery"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lion, axe], secs(15.0));

    s.hero(lion).use_item("item_manta").until_cast();
    s.wait_until(secs(1.0), "Manta illusions standing", |s| {
        s.view_of(lion)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
            .count()
            >= 3
    });

    let mark = s.checkpoint();
    s.hero(lion).face_toward(axe);
    s.hero(lion).cast_on(AbilityId::HEX, axe).until_cast();
    s.wait_until(secs(1.0), "Phylactery ItemProc fires in Dire view", |s| {
        s.events_for(axe)
            .since(mark)
            .raw()
            .iter()
            .any(|ev| matches!(ev.kind, EventKind::ItemProc { .. }))
    });
    let live_carrier = s
        .events_for(axe)
        .since(mark)
        .raw()
        .iter()
        .find_map(|ev| match ev.kind {
            EventKind::ItemProc { carrier, .. } => Some(carrier),
            _ => None,
        });
    let mut projector = TeamProjector::new(Team::Dire);
    let mut replay_carrier = None;
    for rec in s.replay_records() {
        if let Some(ServerMsg::Events { events, .. }) = projector.project_record(&rec) {
            for e in events {
                if let EventKind::ItemProc { carrier, .. } = e {
                    replay_carrier = Some(carrier);
                }
            }
        }
    }
    assert_eq!(live_carrier, Some(None));
    assert_eq!(replay_carrier, Some(None));
}

/// S10-10: Live and `TeamProjector` agree on `TreeFelled` visibility when own team lacks vision.
#[test]
fn replay_tree_felled_visibility_matches_live_for_fogged_own_cut() {
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [lina, axe]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .learn(AbilityId::LIGHT_STRIKE_ARRAY, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, axe], secs(15.0));

    let tree = s
        .session(lina)
        .statics()
        .trees()
        .iter()
        .copied()
        .find(|t| t.within(ARENA_WEST, Fixed::from_int(1500)))
        .expect("a tree exists near ARENA_WEST");
    s.hero(lina)
        .at(tree + Vec2::from_ints(-200, 0))
        .face_toward(tree)
        .hold();

    s.hero(lina)
        .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, tree)
        .until_cast();
    let mark = s.checkpoint();
    s.hero(lina).at(Vec2::from_ints(2000, 2000)).hold();
    s.advance(secs(1.0));

    let live_felled = s
        .events_for(lina)
        .since(mark)
        .raw()
        .iter()
        .any(|ev| matches!(ev.kind, EventKind::TreeFelled { at, .. } if at.within(tree, Fixed::from_int(300))));
    let replay_felled = s
        .project_replay_events(Team::Radiant)
        .into_iter()
        .any(|ev| matches!(ev.kind, EventKind::TreeFelled { at, .. } if at.within(tree, Fixed::from_int(300))));
    assert_eq!(live_felled, replay_felled);
}

#[test]
fn replay_team_projector_matches_live_died_assists_for_disguised_killer() {
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [mk, axe, pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::MONKEY_KING)
                .at(ARENA)
                .item("item_manta"),
            SeatSpec::radiant(HeroId::AXE).at(arena_east(120)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(240)),
        ])
        .build();
    s.hero(mk).use_item("item_manta").until_cast();
    s.advance(ms(350));
    s.hero(pudge).set_pools(10, 100);
    s.hero(axe).attack(pudge);
    s.advance(ms(700));
    s.hero(axe).stop();
    s.hero(pudge).set_pools(1, 100);
    let m0 = s.checkpoint();
    s.hero(mk).attack(pudge);
    s.wait_for_death(pudge, secs(2.0));

    let live_died = s
        .events_for(pudge)
        .since(m0)
        .all()
        .find_map(|ev| match ev.kind {
            EventKind::Died {
                killer, assists, ..
            } => Some((killer, assists)),
            _ => None,
        })
        .expect("Dire observed Pudge death");
    let replay_died = s
        .project_replay_events(Team::Dire)
        .into_iter()
        .find_map(|ev| match ev.kind {
            EventKind::Died {
                killer, assists, ..
            } => Some((killer, assists)),
            _ => None,
        })
        .expect("replay contains Pudge death");
    assert_eq!(
        live_died.0, None,
        "killer masked while MK has active illusions"
    );
    assert_eq!(
        live_died, replay_died,
        "live and replay Died (killer, assists) match"
    );
}

#[test]
fn replay_team_projector_preserves_team_ping_on_visible_dropped_loot() {
    use bota_proto::Audience;
    use bota_proto::Body;
    use bota_proto::Heard;
    use bota_proto::HeroId;
    use bota_proto::Line;
    use bota_proto::Ping;
    use bota_proto::PingAt;
    use bota_proto::PingKind;
    use bota_proto::ServerMsg;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_replay::project::TeamProjector;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [rad, _dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA)
                .item("item_branches"),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2500)),
        ])
        .build();
    s.hero(rad).drop_item("item_branches", arena_east(50));
    s.wait_until(secs(0.6), "dropped branch visible in loot", |s| {
        !s.view_of(rad).loot.is_empty()
    });
    let loot_id = s.view_of(rad).loot[0].id;
    let heard = s.send_line(
        rad,
        Line {
            to: Audience::Team,
            body: Body::Ping(Ping {
                kind: PingKind::Regular,
                at: PingAt::Unit(loot_id),
            }),
        },
    );
    assert!(
        heard.iter().any(|h| matches!(
            h.line.body,
            Body::Ping(Ping {
                at: PingAt::Unit(_),
                ..
            })
        )),
        "live Radiant received dropped-loot entity ping"
    );
    let mut projector = TeamProjector::new(Team::Radiant);
    let replayed_ping = s.replay_records().into_iter().any(|rec| {
        matches!(
            projector.project_record(&rec),
            Some(ServerMsg::Heard(Heard {
                line: Line {
                    body: Body::Ping(Ping {
                        at: PingAt::Unit(_),
                        ..
                    }),
                    ..
                },
                ..
            }))
        )
    });
    assert!(
        replayed_ping,
        "TeamProjector preserves Radiant team ping on dropped loot"
    );
}

#[test]
fn replay_parity_tb_public_conjure_image_and_gyro_homing_missile_mark() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 18: TB public Conjure Image illusions produce exactly 1 LevelUp in live & replay.
    let (mut s, [tb, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA)
                .learn(Ab::CONJURE_IMAGE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
        ])
        .build();
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(ms(150));
    let m0 = s.checkpoint();
    let t_lvl = s.game_time();
    s.hero(tb).level(2);
    s.advance(ms(100));
    let live_lvls = s
        .events_for(axe)
        .since(m0)
        .all()
        .filter(|e| matches!(e.kind, EventKind::LevelUp { .. }))
        .count();
    let replay_lvls = s
        .project_replay_events(Team::Dire)
        .into_iter()
        .filter(|e| e.time >= t_lvl && matches!(e.kind, EventKind::LevelUp { .. }))
        .count();
    assert_eq!(live_lvls, 1);
    assert_eq!(live_lvls, replay_lvls);

    // 19: CasterSide HOMING_MISSILE mark retained in replay after Gyrocopter dies (with caster=None).
    let (mut s2, [gyro, _axe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA)
                .learn(Ab::HOMING_MISSILE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(900)),
        ])
        .build();
    let axe_id = s2.entity_of(gyro, _axe2).unwrap();
    s2.hero(gyro)
        .cast_on(Ab::HOMING_MISSILE, axe_id)
        .until_cast();
    s2.hero(gyro).suicide();
    s2.advance(ms(100));
    let check_mark = s2.checkpoint();
    s2.assert_replay_view_matches_at(Team::Radiant, check_mark, |view| {
        let mark = view
            .units()
            .find(|u| u.team == Team::Dire && u.kind == UnitKind::Hero)
            .expect("Axe visible via Homing Missile")
            .effect(Ef::HOMING_MISSILE)
            .expect("CasterSide HOMING_MISSILE mark retained");
        assert_eq!(mark.caster, None, "dead caster cleared to None");
        (mark.id, mark.caster.is_some())
    });
}
