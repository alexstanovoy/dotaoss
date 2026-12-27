//! Non-VScript shop economy coverage for Diadem (`item_diadem`, Dota 7.42a build 7029).
//!
//! Uses `Order::Buy` and `PlayerSnap::gold()`, outside `dotaoss_testkit`'s VScript oracle export.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn diadem_shop_cost_1000_full_refund_and_half_sellback() {
    let (mut s, [hero, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::PUDGE).east(800)])
            .passive()
            .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);

    // 999 gold cannot buy Diadem (1000).
    s.set_unreliable_gold(hero, 999);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_diadem"),
        })
        .expect_rejected(RejectReason::NotEnoughGold);
    assert!(!s.view(hero).has_item("item_diadem"));
    assert_eq!(s.player(hero).gold(), 999);

    // 1000 gold buys Diadem; selling within 10s refunds full 1000.
    s.set_unreliable_gold(hero, 1000);
    s.hero(hero).buy("item_diadem");
    assert!(s.view(hero).has_item("item_diadem"));
    assert_eq!(s.player(hero).gold(), 0);
    s.advance(4.s());
    let before_full = s.player(hero).gold();
    s.hero(hero).sell("item_diadem");
    assert!(!s.view(hero).has_item("item_diadem"));
    assert_eq!(s.player(hero).gold() - before_full, 1000);

    // After 10s grace window, sellback is 50% (500 gold).
    s.set_unreliable_gold(hero, 1000);
    s.hero(hero).buy("item_diadem");
    s.advance(11.s());
    let before_half = s.player(hero).gold();
    s.hero(hero).sell("item_diadem");
    assert!(!s.view(hero).has_item("item_diadem"));
    assert_eq!(s.player(hero).gold() - before_half, 500);
}
