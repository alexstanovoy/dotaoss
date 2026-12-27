//! Non-VScript shop economy tests for Fluffy Hat (`item_fluffy_hat`).
//!
//! Kept separate because `Order::Buy` and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn fluffy_hat_home_shop_cost_refund_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::AXE);
    s.start_game();
    s.hero(hero).set_gold(5_000);

    // Buyable directly at Home Shop (NOT Secret Shop) for 250g.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_fluffy_hat");
    assert_eq!(g0 - s.player(hero).gold(), 250);
    assert!(s.view(hero).has_item("item_fluffy_hat"));

    // 10s grace window gives full 250g refund.
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_fluffy_hat");
    assert_eq!(s.player(hero).gold() - g1, 250);

    // After 10s sells for 50% (125g).
    s.hero(hero).buy("item_fluffy_hat");
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_fluffy_hat");
    assert_eq!(s.player(hero).gold() - g2, 125);
}
