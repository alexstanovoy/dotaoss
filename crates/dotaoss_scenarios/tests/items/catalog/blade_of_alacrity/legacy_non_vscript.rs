//! Non-VScript shop economy tests for Blade of Alacrity (`item_blade_of_alacrity`).
//!
//! Kept separate because `dotaoss_testkit`'s VScript exporter notes `raw_reads` on `Order::Buy`
//! and `player().gold()` and does not emulate home-shop refund windows.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn blade_of_alacrity_home_shop_cost_full_refund_and_half_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::ANTIMAGE, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(5_000);

    // Home shop purchase deducts exactly 1000g; selling within 10s refunds 100% (1000g).
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_blade_of_alacrity");
    assert_eq!(g0 - s.player(hero).gold(), 1000);
    assert!(s.view(hero).has_item("item_blade_of_alacrity"));

    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_blade_of_alacrity");
    assert_eq!(s.player(hero).gold() - g1, 1000);

    // After the 10s grace window, sellback is 50% (500g).
    s.hero(hero).buy("item_blade_of_alacrity");
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_blade_of_alacrity");
    assert_eq!(s.player(hero).gold() - g2, 500);
}
