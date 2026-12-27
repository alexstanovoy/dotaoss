//! Non-VScript shop stock (free, 2/4, 135s restock), fog vision (1600u), and combine-lock
//! coverage for Observer Ward (`item_ward_observer`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, item};

#[test]
fn ward_observer_free_stock_2_of_4_restock_135s_and_lock_combine() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 500);

    // Initial stock 2, max stock 4, free (0 gold cost).
    let st0 = s
        .view_of(hero)
        .stock_of(Team::Radiant, item("item_ward_observer"))
        .unwrap();
    assert_eq!((st0.left, dotaoss_core::stock_max(st0.item)), (2, Some(4)));
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_ward_observer")
        .buy("item_ward_observer");
    assert_eq!(s.player(hero).gold(), g0);
    assert_eq!(s.view(hero).item_charges("item_ward_observer"), 2);

    // 3rd rejected OutOfStock until 135s restock timer elapses.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_ward_observer"),
        })
        .expect_rejected(RejectReason::OutOfStock);

    s.advance(136.s());
    assert_eq!(
        s.view_of(hero)
            .stock_of(Team::Radiant, item("item_ward_observer"))
            .unwrap()
            .left,
        1
    );

    // Combine lock prevents Observer Ward from auto-merging with Sentry Ward into Ward Dispenser.
    s.hero(hero)
        .set_combine_lock("item_ward_observer", true)
        .buy("item_ward_sentry");
    assert!(s.view(hero).has_item("item_ward_observer"));
    assert!(s.view(hero).has_item("item_ward_sentry"));
    assert!(!s.view(hero).has_item("item_ward_dispenser"));
}

#[test]
fn ward_observer_grants_1600u_vision_in_fog() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_ward_observer"),
        Seat::dire(HeroId::PUDGE).east(1300),
    ])
    .with_fog()
    .passive()
    .build();

    // Place Observer Ward at ARENA_WEST, move Mars far away: foe at +1300u (< 1600u) is visible!
    s.hero(hero)
        .use_item_on("item_ward_observer", ARENA_WEST)
        .until_cast();
    s.hero(hero).at(arena_east(-2500));
    s.advance(200.ms());
    assert!(
        s.can_see(hero, foe),
        "Observer Ward 1600u vision reveals foe at 1300u"
    );

    // Move foe to +1800u (> 1600u from ward at ARENA_WEST): hidden in fog!
    s.hero(foe).at(arena_east(1800));
    s.advance(200.ms());
    assert!(
        !s.can_see(hero, foe),
        "foe at 1800u from Observer Ward is hidden in fog"
    );
}
