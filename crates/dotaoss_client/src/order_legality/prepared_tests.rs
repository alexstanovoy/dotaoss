use super::*;
use crate::order_legality::pseudo_queue::tests::dummy_body;
use crate::order_legality::tests::{sample_ability_slot, sample_learn_player};

fn shop_view(map: &MapDef) -> WorldView {
    let mut hero = dummy_body(300, true);
    hero.pos = map.fountains[0];
    hero.abilities = vec![sample_ability_slot(AbilityId::RAZE_NEAR, 1, 4, false, None)];
    hero.items[0] = Some(ItemView {
        alternate_action: None,
        id: ItemId::BLINK_DAGGER,
        charges: None,
        cooldown_left: 0,
        mute_left: 0,
        mode: None,
        mana_cost: 0,
        range: 1200,
        aim: Some(Aim::Point),
        owner: SlotId(0),
        selling: Some(false),
        dispenser: None,
        locked: Some(false),
        disassembly: None,
        rune: None,
        expires_in: None,
        level: 1,
        sell_price: None,
    });
    let mut player = sample_learn_player(hero.id);
    player.gold = Some(10_000);
    let mut courier = dummy_body(0, false);
    courier.id.idx = 2;
    courier.kind = UnitKind::Courier;
    courier.hero = None;
    courier.pos = map.secret_shops[0].pos;
    courier.abilities = dotaoss_core::COURIER_ABILITIES
        .map(|id| sample_ability_slot(id, 1, 1, false, None))
        .into();
    WorldView {
        viewer: Some(player.team),
        units: vec![hero, courier],
        players: vec![player],
        ..Default::default()
    }
}

fn assert_prepared_matches_fresh(view: &WorldView, map: &MapDef, malformed: bool) {
    let rules = dotaoss_core::default_rules(map);
    let context = || OrderContext::new(view, &view.players[0], map, rules, Catalogue::FULL, false);
    let prepared = context();
    let compare = |unit, order, queue| {
        let actual = prepared.check_prepared(unit, order, queue);
        assert_eq!(
            actual,
            context().check(unit, order, queue),
            "{unit:?} {order:?} {queue}"
        );
        if malformed {
            assert_eq!(actual, Verdict::Unknown(UnknownReason::MalformedView));
        }
    };
    for item in Catalogue::FULL.sold_items().chain([ItemId(u16::MAX)]) {
        compare(None, Order::Buy { item }, false);
    }
    for unit in [None, Some(view.units[0].id), Some(view.units[1].id)] {
        for target in [
            Target::None,
            Target::Pos(map.fountains[1]),
            Target::Unit(view.units[0].id),
        ] {
            for queue in [false, true] {
                for slot in (0..dotaoss_proto::limits::MAX_ABILITY_SLOTS as u8).chain([u8::MAX]) {
                    compare(
                        unit,
                        Order::Cast {
                            slot: AbilitySlot(slot),
                            target,
                        },
                        queue,
                    );
                }
                for slot in (0..=ItemSlot::NEUTRAL.0).chain([u8::MAX]) {
                    compare(
                        unit,
                        Order::Use {
                            slot: ItemSlot(slot),
                            target,
                        },
                        queue,
                    );
                }
                compare(unit, Order::Move { target }, queue);
            }
        }
    }
}

#[test]
fn prepared_order_context_matches_fresh_verdicts_across_carriers_and_malformed_views() {
    let map = dotaoss_core::map_of(MapId(0));
    let mut view = shop_view(map);
    assert_prepared_matches_fresh(&view, map, false);

    view.units[1].hp = 0;
    assert_prepared_matches_fresh(&view, map, false);

    view.units.swap(0, 1);
    assert_prepared_matches_fresh(&view, map, true);
    view.units.swap(0, 1);
    view.units[0].bound.raw = -1;
    assert_prepared_matches_fresh(&view, map, true);
}

fn same_admission_class(actual: Verdict, expected: Verdict) -> bool {
    match (actual, expected) {
        (Verdict::Legal, Verdict::Legal) => true,
        (Verdict::Unknown(a), Verdict::Unknown(b)) => a == b,
        (Verdict::Illegal(_), Verdict::Illegal(_)) => true,
        _ => false,
    }
}

#[test]
fn prepared_target_query_matches_order_context_across_actions_and_targets() {
    let map = dotaoss_core::map_of(MapId(0));
    let mut view = shop_view(map);
    // Add an enemy hero, a unit-targeted spell, a point spell, an on-cooldown spell,
    // a consumable with ally give (Tango), and a ground rune + loot item.
    let mut enemy = dummy_body(600, true);
    enemy.id = EntityId {
        idx: 10,
        generation: 1,
    };
    enemy.team = Team::Dire;
    enemy.owner = Some(SlotId(5));
    view.units[0].abilities.push(sample_ability_slot(
        AbilityId::LAGUNA_BLADE,
        1,
        3,
        false,
        None,
    ));
    let mut cd_spell = sample_ability_slot(AbilityId::LAGUNA_BLADE, 1, 3, false, None);
    cd_spell.cooldown_left = 120;
    view.units[0].abilities.push(cd_spell);
    view.units[0].items[1] = Some(ItemView {
        id: ItemId::TANGO,
        charges: Some(3),
        aim: Some(Aim::Tree),
        ..view.units[0].items[0].expect("blink")
    });
    view.units.push(enemy);
    view.units.sort_by_key(|u| u.id);
    view.loot.push(LootView {
        id: EntityId {
            idx: 20,
            generation: 1,
        },
        item: ItemId::IRON_BRANCH,
        pos: map.fountains[0],
        charges: None,
        level: 1,
        seen_by: None,
    });
    view.runes.push(RuneView {
        id: EntityId {
            idx: 21,
            generation: 1,
        },
        kind: RuneKind::Haste,
        pos: map.fountains[0],
        expires_at: None,
        gold: None,
        seen_by: None,
    });

    let rules = dotaoss_core::default_rules(map);
    let ctx = OrderContext::new(&view, &view.players[0], map, rules, Catalogue::FULL, false);
    let queries = [
        TargetQuery::Move,
        TargetQuery::Attack,
        TargetQuery::Take,
        TargetQuery::Cast(AbilitySlot(0)),
        TargetQuery::Cast(AbilitySlot(1)),
        TargetQuery::Cast(AbilitySlot(2)),
        TargetQuery::Cast(AbilitySlot(10)),
        TargetQuery::Use(ItemSlot(0)),
        TargetQuery::Use(ItemSlot(1)),
        TargetQuery::Use(ItemSlot(2)),
        TargetQuery::Use(ItemSlot::NEUTRAL),
        TargetQuery::Put(ItemSlot(0)),
        TargetQuery::Put(ItemSlot(2)),
    ];
    let end = Vec2::from_ints(1, 0);
    let unknown_id = EntityId {
        idx: 999,
        generation: 1,
    };
    let targets = [
        Target::None,
        Target::Pos(map.fountains[1]),
        Target::Vector {
            start: map.fountains[0],
            end,
        },
        Target::Unit(unknown_id),
        Target::Unit(view.loot[0].id),
        Target::Unit(view.runes[0].id),
    ];

    for unit in [None, Some(view.units[0].id), Some(view.units[1].id)] {
        for query in queries {
            let prep = ctx.prepare_target_query(unit, query);
            for target in targets {
                let expected = ctx.check(unit, query.order(target), false);
                let actual = prep.check(target);
                assert!(
                    same_admission_class(actual, expected),
                    "unit={unit:?} query={query:?} target={target:?} actual={actual:?} expected={expected:?}"
                );
                if matches!(target, Target::Unit(_)) && !prep.may_admit_unit() {
                    assert!(
                        expected.is_illegal(),
                        "false negative may_admit_unit for {query:?}"
                    );
                }
            }
            for mark in &view.units {
                let exp_u = ctx.check(unit, query.order(Target::Unit(mark.id)), false);
                let act_u = prep.check_unit(mark);
                assert!(
                    same_admission_class(act_u, exp_u),
                    "check_unit mismatch unit={unit:?} query={query:?} mark={:?} actual={act_u:?} expected={exp_u:?}",
                    mark.id
                );
                if !prep.may_admit_unit() {
                    assert!(
                        exp_u.is_illegal(),
                        "false negative may_admit_unit on unit for {query:?}"
                    );
                }
                let exp_vu = ctx.check(
                    unit,
                    query.order(Target::VectorUnit { unit: mark.id, end }),
                    false,
                );
                let act_vu = prep.check_vector_unit(mark, end);
                assert!(
                    same_admission_class(act_vu, exp_vu),
                    "check_vector_unit mismatch unit={unit:?} query={query:?} mark={:?} actual={act_vu:?} expected={exp_vu:?}",
                    mark.id
                );
                if !prep.may_admit_vector_unit() {
                    assert!(
                        exp_vu.is_illegal(),
                        "false negative may_admit_vector_unit on unit for {query:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn wire_v2_shared_control_rejects_an_out_of_range_seat_as_malformed() {
    let map = dotaoss_core::map_of(MapId(0));
    let mut view = shop_view(map);
    view.players[0].slot = SlotId(u8::MAX);
    view.units[0].controllable_by = Some(1);
    let context = OrderContext::new(
        &view,
        &view.players[0],
        map,
        dotaoss_core::default_rules(map),
        Catalogue::FULL,
        false,
    );
    assert_eq!(
        context.check(
            None,
            Order::Move {
                target: Target::Pos(map.fountains[1]),
            },
            false,
        ),
        Verdict::Unknown(UnknownReason::MalformedView)
    );
}

#[test]
fn courier_shop_access_follows_the_current_view() {
    let map = dotaoss_core::map_of(MapId(0));
    let view = shop_view(map);
    let mut away = view.clone();
    away.units[1].pos = map.fountains[0];
    let mut ctx = OrderContext::new(
        &view,
        &view.players[0],
        map,
        dotaoss_core::default_rules(map),
        Catalogue::FULL,
        false,
    );
    let order = Order::Buy {
        item: ItemId::DEMON_EDGE,
    };
    assert_eq!(ctx.check_prepared(None, order, false), Verdict::Legal);
    assert!(
        dotaoss_core::courier_shop_access(
            &dotaoss_core::MapShop::new(map, &ctx.rules),
            view.units[1].pos,
            view.units[1].bound
        )
        .secret
    );
    assert_eq!(ctx.check_prepared(None, order, false), Verdict::Legal);

    ctx.view = &away;
    assert_eq!(
        ctx.check(None, order, false),
        Verdict::Illegal(RejectReason::NotAtShop)
    );
    ctx.view = &view;
    assert_eq!(ctx.check(None, order, false), Verdict::Legal);
}

#[test]
fn purchase_access_follows_the_current_rules() {
    let map = dotaoss_core::map_of(MapId(0));
    let mut away = shop_view(map);
    away.units[1].pos = map.fountains[0];
    let mut ctx = OrderContext::new(
        &away,
        &away.players[0],
        map,
        dotaoss_core::default_rules(map),
        Catalogue::FULL,
        false,
    );
    let secret_item = Order::Buy {
        item: ItemId::DEMON_EDGE,
    };
    assert_eq!(
        ctx.check_prepared(None, secret_item, false),
        Verdict::Illegal(RejectReason::NotAtShop)
    );

    ctx.rules.universal_shop = true;
    assert_eq!(
        ctx.check_prepared(None, secret_item, false),
        Verdict::Legal,
        "enabling universal_shop on OrderContext::rules must bypass stale cached shop verdicts"
    );

    let mut far_from_fountain = away.clone();
    far_from_fountain.units[0].pos.x = map.fountains[0].x + Fixed::from_int(2_000);
    far_from_fountain.units[1].pos = far_from_fountain.units[0].pos;
    let filler = away.units[0].items[0];
    far_from_fountain.players[0].stash = Some(vec![filler; dotaoss_core::rules::STASH_SLOTS]);
    let mut wide_rules = dotaoss_core::default_rules(map);
    wide_rules.shop_range = 2_500;
    let mut range_ctx = OrderContext::new(
        &far_from_fountain,
        &far_from_fountain.players[0],
        map,
        wide_rules,
        Catalogue::FULL,
        false,
    );
    let home_item = Order::Buy {
        item: ItemId::CIRCLET,
    };
    assert_eq!(
        range_ctx.check_prepared(None, home_item, false),
        Verdict::Legal
    );
    range_ctx.rules.shop_range = 100;
    assert_eq!(
        range_ctx.check_prepared(None, home_item, false),
        Verdict::Illegal(RejectReason::InventoryFull),
        "shrinking shop_range on OrderContext::rules must bypass stale cached shop verdicts"
    );
}

#[test]
fn prepared_buy_prefix_matches_uncached_across_full_catalogue_and_stock() {
    let map = dotaoss_core::map_of(MapId(0));
    let mut view = shop_view(map);
    view.stock = vec![
        StockView {
            team: Team::Dire,
            item: ItemId::OBSERVER_WARD,
            left: 0,
            max: 4,
            restock_left: 100,
        },
        StockView {
            team: Team::Radiant,
            item: ItemId::OBSERVER_WARD,
            left: 2,
            max: 4,
            restock_left: 0,
        },
        StockView {
            team: Team::Radiant,
            item: ItemId::SMOKE_OF_DECEIT,
            left: 0,
            max: 3,
            restock_left: 300,
        },
    ];
    for gold in [0, 75, 500, 10_000] {
        view.players[0].gold = Some(gold);
        let rules = dotaoss_core::default_rules(map);
        let prepared =
            OrderContext::new(&view, &view.players[0], map, rules, Catalogue::FULL, false);
        for item in Catalogue::FULL.sold_items() {
            let fresh =
                OrderContext::new(&view, &view.players[0], map, rules, Catalogue::FULL, false);
            assert_eq!(
                prepared.check_prepared(None, Order::Buy { item }, false),
                fresh.check(None, Order::Buy { item }, false),
                "gold={gold} item={item:?}"
            );
        }
    }
}

#[test]
fn buy_checks_payment_and_placement_before_relying_on_private_stock() {
    let map = dotaoss_core::map_of(MapId(0));
    let mut view = shop_view(map);
    let check = |view: &WorldView| {
        OrderContext::new(
            view,
            &view.players[0],
            map,
            dotaoss_core::default_rules(map),
            Catalogue::FULL,
            false,
        )
        .check(
            None,
            Order::Buy {
                item: ItemId::SMOKE_OF_DECEIT,
            },
            false,
        )
    };
    assert_eq!(check(&view), Verdict::Unknown(UnknownReason::HiddenState));
    view.players[0].gold = Some(0);
    assert_eq!(check(&view), Verdict::Illegal(RejectReason::NotEnoughGold));
    view.players[0].gold = Some(10_000);
    view.stock.push(StockView {
        team: Team::Radiant,
        item: ItemId::SMOKE_OF_DECEIT,
        left: 0,
        max: 3,
        restock_left: 300,
    });
    assert_eq!(check(&view), Verdict::Illegal(RejectReason::OutOfStock));
    let filler = view.units[0].items[0];
    view.units[0].items.fill(filler);
    view.players[0].stash = Some(vec![filler; dotaoss_core::rules::STASH_SLOTS]);
    assert_eq!(check(&view), Verdict::Illegal(RejectReason::InventoryFull));
}

#[test]
fn order_legality_ledger_replaces_same_tick_orders_and_forgets_rejections() {
    use crate::order_legality::pseudo_queue::PseudoQueue;
    use crate::{ControlledUnit, IssuedOrder};
    let mut unit = crate::session::tests::unit_row(1, UnitKind::Hero, 600);
    unit.abilities
        .push(sample_ability_slot(AbilityId::MEAT_HOOK, 1, 4, false, None));
    unit.cast = Some(dotaoss_proto::CastView {
        ability: Some(AbilityId::MEAT_HOOK),
        goes_off_in: 10,
    });
    let cast = IssuedOrder::hero(Order::Cast {
        slot: AbilitySlot(0),
        target: Target::Pos(unit.pos),
    });
    let mut ledger = PseudoQueue::default();
    ledger.observe(Some(&unit), None);
    ledger.give(1, cast, 10, &unit);
    ledger.give(2, cast, 10, &unit);
    assert!(
        !ledger.waits(1),
        "same-tick replacement must roll back the earlier issue"
    );
    assert!(ledger.waits(2));
    assert_eq!(ledger.owed(ControlledUnit::Hero).len(), 1);
    ledger.reject(2);
    assert!(ledger.owed(ControlledUnit::Hero).is_empty());
    ledger.give(3, cast, 11, &unit);
    unit.hp = 0;
    ledger.observe(Some(&unit), None);
    assert!(!ledger.waits(3), "death clears the previous body's debt");
}

#[test]
fn order_legality_reservations_keep_pending_mana_and_item_slots_until_a_halt() {
    use crate::order_legality::{Reservations, pseudo_queue::PseudoQueue};
    use crate::{ControlledUnit, IssuedOrder};
    let mut unit = crate::session::tests::unit_row(1, UnitKind::Hero, 600);
    let mut first = sample_ability_slot(AbilityId::RAZE_NEAR, 1, 4, false, None);
    first.mana_cost = Some(100);
    unit.abilities.push(first);
    unit.cast = Some(dotaoss_proto::CastView {
        ability: Some(first.id),
        goes_off_in: 10,
    });
    let mut ledger = PseudoQueue::default();
    ledger.observe(Some(&unit), None);
    ledger.give(
        1,
        IssuedOrder::hero(Order::Put {
            slot: ItemSlot(2),
            target: Target::None,
        }),
        1,
        &unit,
    );
    let reserved = Reservations::of(&unit, ledger.owed(ControlledUnit::Hero));
    assert!(reserved.names(2));
    assert!(!reserved.allows_take());
    assert!(!reserved.allows_cast(149, AbilityId::MEAT_HOOK, 50, true));
    assert!(reserved.allows_cast(150, AbilityId::MEAT_HOOK, 50, true));
    assert!(
        !reserved.allows_cast(300, first.id, 100, false),
        "the spell in hand is ahead of itself"
    );
    ledger.give(
        2,
        IssuedOrder::hero(Order::Move {
            target: Target::None,
        }),
        2,
        &unit,
    );
    unit.cast = None;
    ledger.observe(Some(&unit), None);
    let free = Reservations::of(&unit, ledger.owed(ControlledUnit::Hero));
    assert!(!free.names(2));
    assert!(free.allows_take());
    assert!(free.allows_cast(50, AbilityId::MEAT_HOOK, 50, true));
}

#[test]
fn order_legality_slot_hints_require_proven_resources_and_accept_a_stored_rune() {
    let mut ability = sample_ability_slot(AbilityId::MEAT_HOOK, 1, 4, false, None);
    ability.mana_cost = Some(1);
    assert_eq!(
        ability_resources(&ability, 1),
        Verdict::Unknown(UnknownReason::RoundedMana)
    );
    assert_eq!(ability_resources(&ability, 2), Verdict::Legal);
    ability.mana_cost = Some(-1);
    assert_eq!(
        ability_resources(&ability, 100),
        Verdict::Unknown(UnknownReason::MalformedView)
    );
    let mut bottle = shop_view(dotaoss_core::map_of(MapId(0))).units[0].items[0].unwrap();
    bottle.id = ItemId::BOTTLE;
    bottle.aim = Some(Aim::Own);
    bottle.charges = Some(0);
    bottle.rune = Some(StoredRune {
        kind: RuneKind::Haste,
        ticks_left: Some(100),
    });
    assert_eq!(item_resources(&bottle, ItemSlot(0), 0), Verdict::Legal);
    bottle.rune = None;
    assert_eq!(
        item_resources(&bottle, ItemSlot(0), 0),
        Verdict::Illegal(RejectReason::NoCharges)
    );
}
