//! Non-VScript shop stock, restock timer, sellback, and fog-of-war zero ground vision tests for
//! Sentry Ward (`item_ward_sentry`); the Tempest Double check is oracle-verified in `mod.rs`.

use dotaoss_proto::{HeroId, Order, Team, UnitKind};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, item};

#[test]
fn ward_sentry_stock_initial_3_restock_70s_cost_50_and_sellback() {
    // Start right at match start (-89s, before first 70s restock tick): initial stock is exact 3.
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([Seat::rad(HeroId::SNIPER), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(1000);
    s.advance(100.ms());

    // Initial stock is 3 at 50g each (150g total). 4th purchase is rejected out of stock!
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_ward_sentry")
        .buy("item_ward_sentry")
        .buy("item_ward_sentry");
    assert_eq!(s.player(hero).gold(), g0 - 150);
    assert_eq!(s.view(hero).item_charges("item_ward_sentry"), 3);

    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_ward_sentry"),
        })
        .expect_any_rejected();

    // After 70s restock interval, 1 more Sentry Ward is back in stock!
    s.advance(71.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_ward_sentry");
    assert_eq!(s.player(hero).gold(), g1 - 50);
    assert_eq!(s.view(hero).item_charges("item_ward_sentry"), 4);

    // Move past horn (start_game) + wait > 10s grace: selling 4 Sentries refunds 50% (4 * 25 = 100g).
    s.start_game();
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_ward_sentry");
    assert_eq!(s.player(hero).gold(), g2 + 100);
}

#[test]
fn ward_sentry_provides_zero_ground_vision_in_fog() {
    let (mut s, [sniper, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(false)
        .at_game_time(10)
        .seats([
            Seat::rad(HeroId::SNIPER)
                .at(ARENA_WEST)
                .item("item_ward_sentry"),
            Seat::dire(HeroId::EARTHSHAKER).east(300),
        ])
        .passive()
        .build();

    s.hero(sniper)
        .use_item_on("item_ward_sentry", arena_east(100))
        .until_cast();
    // Move Sniper back to fountain so only the Sentry Ward sits near foe.
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(sniper).at(fountain);
    s.advance(15.s());

    // Sentry Ward is alive on Radiant side, yet grants 0 ground vision of foe 200 u away.
    assert!(
        s.view_of(sniper)
            .units()
            .any(|u| u.kind == UnitKind::WardSentry)
    );
    assert!(s.entity_of(sniper, foe).is_none());
}

#[test]
fn observer_and_sentry_wards_project_distinct_kinds_and_templates() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .at(ARENA_WEST)
            .item("item_ward_observer"),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    s.hero(hero)
        .use_item_on("item_ward_observer", arena_east(150))
        .until_cast();
    s.hero(hero).item("item_ward_sentry");
    s.advance(100.ms());
    s.hero(hero)
        .use_item_on("item_ward_sentry", arena_east(260))
        .until_cast();
    s.advance(100.ms());

    let view = s.view_of(hero);
    let obs = view
        .units()
        .find(|u| u.kind == UnitKind::Ward)
        .expect("planted Observer Ward");
    let sen = view
        .units()
        .find(|u| u.kind == UnitKind::WardSentry)
        .expect("planted Sentry Ward");
    assert_ne!(obs.kind, sen.kind);
    assert_ne!(obs.template, sen.template);
    assert_eq!(
        obs.template.and_then(|t| t.key()),
        Some("npc_dota_observer_wards")
    );
    assert_eq!(
        sen.template.and_then(|t| t.key()),
        Some("npc_dota_sentry_wards")
    );
}
