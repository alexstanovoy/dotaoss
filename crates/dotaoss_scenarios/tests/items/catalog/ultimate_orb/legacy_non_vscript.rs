//! Non-VScript Secret Shop & economy coverage for Ultimate Orb (`item_ultimate_orb`, build 7029).
//!
//! Uses `Order::Buy`, Secret Shop zone admission, and `PlayerSnap::gold()`, outside
//! `dotaoss_testkit`'s VScript oracle export.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn ultimate_orb_secret_shop_only_cost_2800_and_sellback() {
    let (mut s, [hero, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::PUDGE).east(800)])
            .passive()
            .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);

    // Home fountain cannot purchase Secret Shop item even with enough gold.
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 2800);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_ultimate_orb"),
        })
        .expect_rejected(RejectReason::NotAtShop);
    assert!(!s.view(hero).has_item("item_ultimate_orb"));
    assert_eq!(s.player(hero).gold(), 2800);

    // Secret Shop rejects 2799 gold, accepts 2800 gold.
    s.hero(hero).at(secret);
    s.set_unreliable_gold(hero, 2799);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_ultimate_orb"),
        })
        .expect_rejected(RejectReason::NotEnoughGold);
    assert!(!s.view(hero).has_item("item_ultimate_orb"));

    s.set_unreliable_gold(hero, 2800);
    s.hero(hero).buy("item_ultimate_orb");
    assert!(s.view(hero).has_item("item_ultimate_orb"));
    assert_eq!(s.player(hero).gold(), 0);

    // 10s full refund (2800) vs >10s 50% sellback (1400).
    s.advance(4.s());
    let before_full = s.player(hero).gold();
    s.hero(hero).sell("item_ultimate_orb");
    assert!(!s.view(hero).has_item("item_ultimate_orb"));
    assert_eq!(s.player(hero).gold() - before_full, 2800);

    s.set_unreliable_gold(hero, 2800);
    s.hero(hero).buy("item_ultimate_orb");
    s.advance(11.s());
    let before_half = s.player(hero).gold();
    s.hero(hero).sell("item_ultimate_orb");
    assert!(!s.view(hero).has_item("item_ultimate_orb"));
    assert_eq!(s.player(hero).gold() - before_half, 1400);
}
