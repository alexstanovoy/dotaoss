//! Non-VScript shop economy coverage for Cloak (`item_cloak`, Dota 7.42a build 7029).
//!
//! Uses `Order::Buy` and `PlayerSnap::gold()`, which are outside `dotaoss_testkit`'s VScript
//! oracle export (`Order::Buy` marks `raw_reads`; gold has no `ObservedActor` field).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn cloak_shop_cost_900_full_refund_and_half_sellback() {
    let (mut s, [hero, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::PUDGE).east(800)])
            .passive()
            .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 899);

    // 899 gold is 1 short of 900.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_cloak"),
        })
        .expect_rejected(RejectReason::NotEnoughGold);
    assert!(!s.view(hero).has_item("item_cloak"));
    assert_eq!(s.player(hero).gold(), 899);

    // Exact 900 gold buys Cloak; selling within 10s grace window refunds full 900.
    s.set_unreliable_gold(hero, 900);
    s.hero(hero).buy("item_cloak");
    assert!(s.view(hero).has_item("item_cloak"));
    assert_eq!(s.player(hero).gold(), 0);
    s.advance(5.s());
    let before_full = s.player(hero).gold();
    s.hero(hero).sell("item_cloak");
    assert!(!s.view(hero).has_item("item_cloak"));
    assert_eq!(s.player(hero).gold() - before_full, 900);

    // Re-buy and sell after 10s grace window -> 50% sellback (450 gold).
    s.set_unreliable_gold(hero, 900);
    s.hero(hero).buy("item_cloak");
    s.advance(11.s());
    let before_half = s.player(hero).gold();
    s.hero(hero).sell("item_cloak");
    assert!(!s.view(hero).has_item("item_cloak"));
    assert_eq!(s.player(hero).gold() - before_half, 450);
}
