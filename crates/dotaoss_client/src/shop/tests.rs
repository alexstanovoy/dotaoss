use super::*;
use crate::session::tests::{test_match_info, test_shop_zone, unit_row, view_at};
use dotaoss_core::Berth;
use dotaoss_proto::{Fixed, Kit, SlotId, Team, UnitKind, Vec2};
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
        dotaoss_core::place_shop_purchase(view.players[0].slot, &[item], &context),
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
        dotaoss_core::place_shop_purchase(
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
        dotaoss_core::place_shop_purchase(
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

#[test]
fn a_part_in_hand_comes_off_what_the_shop_asks() {
    use crate::shop::{price_for, whole_price};
    let parts = [ItemId::BOOTS, ItemId::GLOVES, ItemId::BELT];
    let price = |item| whole_price(item).expect("sold");
    let built: i32 = parts.iter().map(|part| price(*part)).sum();
    assert_eq!(
        price_for(ItemId::POWER_TREADS, &[], None),
        built,
        "with nothing in hand the parts are asked for"
    );
    assert_eq!(
        price_for(ItemId::POWER_TREADS, &[ItemId::BOOTS], None),
        built - price(ItemId::BOOTS),
        "the boots already worn are not asked for twice"
    );
    assert_eq!(
        price_for(ItemId::BOOTS, &[ItemId::BOOTS], None),
        price(ItemId::BOOTS),
        "but a second of what is bought whole costs the whole of it"
    );
    assert_eq!(
        price_for(ItemId::POWER_TREADS, &[ItemId::POWER_TREADS], None),
        built,
        "and a second built one is built out of fresh parts"
    );
}

fn boots() -> ItemView {
    ItemView {
        alternate_action: None,
        expires_in: None,
        level: 1,
        id: ItemId::BOOTS,
        charges: None,
        cooldown_left: 0,
        mute_left: 0,
        mode: None,
        mana_cost: 0,
        range: 0,
        aim: None,
        owner: SlotId(0),
        selling: Some(false),
        dispenser: None,
        locked: Some(false),
        disassembly: None,
        rune: None,
        sell_price: None,
    }
}

#[test]
fn only_what_the_seat_bought_and_keeps_counts_toward_the_price() {
    let mut body = unit_row(1, UnitKind::Hero, 600);
    let kept = boots();
    let sold = ItemView {
        id: ItemId::GLOVES,
        selling: Some(true),
        ..kept
    };
    let found = ItemView {
        id: ItemId::BELT,
        owner: SlotId(1),
        ..kept
    };
    body.items = vec![Some(kept), Some(sold), Some(found)];
    let mut view = view_at(1, vec![body]);
    let seat = &mut view.players[0];
    seat.stash = Some(vec![Some(ItemView {
        id: ItemId::BLADES_OF_ATTACK,
        ..kept
    })]);

    assert_eq!(
        held_items(&view, &view.players[0]),
        vec![ItemId::BOOTS, ItemId::BLADES_OF_ATTACK],
        "a part marked for sale or bought by another seat is not spent on a build"
    );
}

#[test]
fn the_next_hit_is_what_the_server_would_land() {
    use crate::{HitRange, next_hit_raised};
    let next_hit =
        |attacker: &UnitView, target: &UnitView| next_hit_raised(attacker, target, target.armor, 0);
    let blade = |mute_left| ItemView {
        id: ItemId::QUELLING_BLADE,
        mute_left,
        ..boots()
    };
    let mut hero = unit_row(1, UnitKind::Hero, 600);
    hero.attack_damage = 45;
    hero.attack_damage_min = 40;
    hero.attack_damage_max = 50;
    // Two working blades, one muted, one in the backpack: the two quell once ("Effects of multiple
    // quelling blades do not stack", the install's Quelling Blade note; each kind of quell counts once).
    hero.items = vec![
        Some(blade(0)),
        Some(blade(30)),
        Some(blade(0)),
        None,
        None,
        None,
        Some(blade(0)),
    ];
    let mut creep = unit_row(1, UnitKind::Hero, 600);
    creep.kind = UnitKind::CreepMelee;
    creep.team = Team::Dire;
    creep.armor = Fixed::from_int(2);
    // (40 + 8), (45 + 8) and (50 + 8), each times 100 / 112, rounded down.
    assert_eq!(
        next_hit(&hero, &creep),
        HitRange {
            least: 42,
            mid: 47,
            most: 51
        }
    );
    // A ranged hero's blade adds 4, not 8: (40 + 4), (45 + 4), (50 + 4).
    let mut fiend = hero.clone();
    fiend.hero = Some(dotaoss_proto::HeroId::SHADOW_FIEND);
    assert_eq!(
        next_hit(&fiend, &creep),
        HitRange {
            least: 39,
            mid: 43,
            most: 48
        }
    );

    // The creep bonus is worth nothing against a tower, which also takes half.
    let mut tower = creep.clone();
    tower.kind = UnitKind::Tower;
    tower.armor = Fixed::ZERO;
    assert_eq!(
        next_hit(&hero, &tower),
        HitRange {
            least: 20,
            mid: 22,
            most: 25
        }
    );
}

#[test]
fn a_seat_quotes_remaining_parts_on_the_current_view_only() {
    use crate::{ClientSession, SessionOptions};
    let statics = shop_statics(false);
    let mut seat =
        ClientSession::seat(statics.clone(), SlotId(0), None, SessionOptions::default()).unwrap();
    let mut observer = ClientSession::spectator(statics, SessionOptions::default());
    let item = ItemId::POWER_TREADS;
    assert_eq!(quote(&seat, item), None);
    let mut view = shop_view();
    view.units[0].items[0] = Some(boots());
    observer.ingest_snapshot(view.clone(), &mut ()).unwrap();
    assert_eq!(quote(&observer, item), None);
    seat.ingest_snapshot(view.clone(), &mut ()).unwrap();
    let first = quote(&seat, item).unwrap();
    let expected_first =
        u32::try_from(whole_price(item).unwrap() - whole_price(ItemId::BOOTS).unwrap()).unwrap();
    assert_eq!(first.gold, expected_first);
    assert_eq!(first.recipe_gold, expected_first);
    assert!(!first.parts.contains(&ItemId::BOOTS));
    assert!(first.access.base);
    assert!(!first.access.secret);
    assert_eq!(first.availability, PurchaseAvailability::Available);
    assert!(!first.owned);
    assert!(quote(&seat, ItemId::BOOTS).unwrap().owned);
    assert_eq!(quote(&seat, ItemId(u16::MAX)), None);

    seat.ingest_events(view.tick, &[], &mut ()).unwrap();
    view.tick += 1;
    view.units[0].items[0] = None;
    view.units[0].pos = Vec2::from_ints(5000, 5000);
    seat.ingest_snapshot(view, &mut ()).unwrap();
    let next = quote(&seat, item).unwrap();
    let expected_next = u32::try_from(whole_price(item).unwrap()).unwrap();
    assert_eq!(next.gold, expected_next);
    assert_eq!(next.recipe_gold, expected_next);
    assert!(next.parts.contains(&ItemId::BOOTS));
    assert!(!next.access.base);
    assert!(!next.owned);
}

#[test]
fn buyer_for_view_returns_none_on_held_overflow() {
    let statics = shop_statics(false);
    let mut view = shop_view();
    view.units[0].items = vec![Some(boots()); crate::OWN_ITEM_SLOTS + 1];
    view.players[0].unit = Some(view.units[0].id);
    assert!(Buyer::for_view(&view, SlotId(0), &statics).is_none());

    view.units[0].items.pop();
    assert!(Buyer::for_view(&view, SlotId(0), &statics).is_some());
}
