//! Non-VScript shop economy tests for Hyperstone (`item_hyperstone`).
//!
//! Kept separate because `Order::Buy`, `player().gold()`, and Secret Shop zone admission are
//! outside VScript oracle export.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn hyperstone_secret_shop_only_cost_refund_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::AXE, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(10_000);

    // Rejected at Home Shop (Secret Shop only).
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_hyperstone"),
        })
        .expect_rejected(RejectReason::NotAtShop);

    // Accepted at Secret Shop for exactly 2000g.
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(secret);
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_hyperstone");
    assert_eq!(g0 - s.player(hero).gold(), 2000);
    assert!(s.view(hero).has_item("item_hyperstone"));

    // 10s grace window refunds 100% (2000g).
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_hyperstone");
    assert_eq!(s.player(hero).gold() - g1, 2000);

    // After 10s sells for 50% (1000g).
    s.hero(hero).buy("item_hyperstone");
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_hyperstone");
    assert_eq!(s.player(hero).gold() - g2, 1000);
}
