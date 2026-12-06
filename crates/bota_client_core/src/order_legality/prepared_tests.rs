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
    courier.abilities = bota_core::COURIER_ABILITIES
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
    let rules = bota_core::default_rules(map);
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
                for slot in (0..bota_proto::limits::MAX_ABILITY_SLOTS as u8).chain([u8::MAX]) {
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
    let map = bota_core::map_of(MapId(0));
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

#[test]
fn wire_v2_shared_control_rejects_an_out_of_range_seat_as_malformed() {
    let map = bota_core::map_of(MapId(0));
    let mut view = shop_view(map);
    view.players[0].slot = SlotId(u8::MAX);
    view.units[0].controllable_by = Some(1);
    let context = OrderContext::new(
        &view,
        &view.players[0],
        map,
        bota_core::default_rules(map),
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
fn prepared_shop_access_is_reused_and_respects_reassigned_public_inputs() {
    let map = bota_core::map_of(MapId(0));
    let view = shop_view(map);
    let mut away = view.clone();
    away.units[1].pos = map.fountains[0];
    let mut ctx = OrderContext::new(
        &view,
        &view.players[0],
        map,
        bota_core::default_rules(map),
        Catalogue::FULL,
        false,
    );
    let order = Order::Buy {
        item: ItemId::DEMON_EDGE,
    };
    assert_eq!(ctx.check_prepared(None, order, false), Verdict::Legal);
    let cached = ctx.purchase.get().expect("prepared shop access");
    assert!(cached.courier.as_ref().unwrap().shops.secret);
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
fn prepared_purchase_cache_respects_reassigned_rules() {
    let map = bota_core::map_of(MapId(0));
    let mut away = shop_view(map);
    away.units[1].pos = map.fountains[0];
    let mut ctx = OrderContext::new(
        &away,
        &away.players[0],
        map,
        bota_core::default_rules(map),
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
    assert!(ctx.purchase.get().is_some());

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
    far_from_fountain.players[0].stash = Some(vec![filler; bota_core::rules::STASH_SLOTS]);
    let mut wide_rules = bota_core::default_rules(map);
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
    let map = bota_core::map_of(MapId(0));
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
        let rules = bota_core::default_rules(map);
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
