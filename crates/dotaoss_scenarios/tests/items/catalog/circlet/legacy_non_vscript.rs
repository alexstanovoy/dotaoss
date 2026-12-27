//! Non-VScript shop economy tests for Circlet (`item_circlet`).
//!
//! Kept separate because `Order::Buy` and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn circlet_home_shop_cost_full_refund_and_odd_half_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::AXE, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(5_000);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_circlet");
    assert_eq!(g0 - s.player(hero).gold(), 155);

    // Full refund within 10s grace window.
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_circlet");
    assert_eq!(s.player(hero).gold() - g1, 155);

    // Odd cost 155g after 10s sells for floor(155 / 2) = 77g.
    s.hero(hero).buy("item_circlet");
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_circlet");
    assert_eq!(s.player(hero).gold() - g2, 77);
}
