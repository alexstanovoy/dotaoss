use super::*;
use crate::session::tests::{test_match_info, test_shop_zone, unit_row, view_at};
use bota_proto::{Kit, Vec2};
use std::sync::Arc;

fn shop_statics(universal: bool) -> Arc<MatchStatic> {
    let mut info = test_match_info();
    info.fountains = [Vec2::from_ints(2200, 2600), Vec2::from_ints(15500, 15500)];
    info.rules.shop_range = 200;
    info.secret_shops = vec![test_shop_zone(4000, 4000)];
    info.rules.universal_shop = universal;
    MatchStatic::new(&info).unwrap()
}

fn shop_view() -> WorldView {
    let mut hero = unit_row(1, UnitKind::Hero, 600);
    hero.pos = Vec2::from_ints(2200, 2600);
    hero.items = vec![None];
    let mut courier = unit_row(2, UnitKind::Courier, 100);
    courier.pos = Vec2::from_ints(5000, 5000);
    courier.items = vec![None];
    let mut view = view_at(1, vec![hero, courier]);
    view.players[0].gold = Some(5000);
    view
}

#[test]
fn base_purchases_reach_the_hero_at_home_and_the_stash_when_away() {
    let statics = shop_statics(false);
    let mut view = shop_view();
    let item = ItemId::CIRCLET;
    let context = purchase_context(&view, &view.players[0], &statics);
    assert!(at_home_shop(&context));
    assert!(unit_at_home_shop(&view.units[0], &statics));
    assert!(stash_accessible(&view, &view.players[0], &statics));
    assert!(purchase_fits(&view, &view.players[0], &statics, item));
    assert_eq!(
        bota_core::place_shop_purchase(view.players[0].slot, &[item], &context),
        Ok(vec![Berth::Bag(0)])
    );

    view.units[0].pos = Vec2::from_ints(5000, 5000);
    let player = &view.players[0];
    assert!(!stash_accessible(&view, player, &statics));
    assert_eq!(
        purchase_availability(&view, player, &statics, item),
        PurchaseAvailability::Available
    );
    assert!(purchase_fits(&view, player, &statics, item));
    assert_eq!(
        bota_core::place_shop_purchase(
            player.slot,
            &[item],
            &purchase_context(&view, player, &statics)
        ),
        Ok(vec![Berth::Stash(0)])
    );
}

#[test]
fn normal_respawn_keeps_stash_access_and_reincarnation_does_not() {
    let statics = shop_statics(false);
    let mut view = shop_view();
    let player = &mut view.players[0];
    player.respawn_left = 30;
    player.kit = Some(Kit {
        abilities: Vec::new(),
        items: vec![None],
        town_portal: None,
        sellable_slots: 0,
        reincarnating: false,
        neutral: None,
        max_hp: 0,
        max_mana: 0,
        recap: None,
    });
    assert!(stash_accessible(&view, &view.players[0], &statics));
    view.players[0].kit.as_mut().unwrap().reincarnating = true;
    assert!(!stash_accessible(&view, &view.players[0], &statics));
}

#[test]
fn a_courier_at_a_secret_shop_can_receive_secret_parts() {
    let statics = shop_statics(false);
    let mut view = shop_view();
    let item = ItemId::DEMON_EDGE;
    assert_eq!(
        purchase_availability(&view, &view.players[0], &statics, item),
        PurchaseAvailability::NoShop
    );

    view.units[1].pos = statics.secret_shops()[0].pos;
    let player = &view.players[0];
    let context = purchase_context(&view, player, &statics);
    assert!(unit_at_secret_shop(&view.units[1], &statics));
    assert!(at_secret_shop(&context));
    assert!(secret_shop_accessible(&context));
    assert_eq!(
        purchase_availability(&view, player, &statics, item),
        PurchaseAvailability::Available
    );
    assert!(purchase_fits(&view, player, &statics, item));
    assert_eq!(
        bota_core::place_shop_purchase(
            player.slot,
            &[item],
            &purchase_context(&view, player, &statics)
        ),
        Ok(vec![Berth::Courier(0)])
    );
}

#[test]
fn universal_shop_sells_secret_parts_without_physical_secret_shop_access() {
    let statics = shop_statics(true);
    let view = shop_view();
    let player = &view.players[0];
    let context = purchase_context(&view, player, &statics);
    assert!(!at_secret_shop(&context));
    assert!(secret_shop_accessible(&context));
    assert_eq!(
        purchase_availability(&view, player, &statics, ItemId::DEMON_EDGE),
        PurchaseAvailability::Available
    );
}
