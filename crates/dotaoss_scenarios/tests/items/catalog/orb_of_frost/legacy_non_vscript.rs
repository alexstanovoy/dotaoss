//! Non-VScript shop economy tests for Orb of Frost (`item_orb_of_frost`).
//!
//! Kept separate because `Order::Buy` and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn orb_of_frost_shop_cost_full_refund_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(5000);

    // 1. Cost 300g, full refund within 10s.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_orb_of_frost");
    assert_eq!(g0 - s.player(hero).gold(), 300);
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_orb_of_frost");
    assert_eq!(s.player(hero).gold() - g1, 300);

    // 2. After 10s, 50% sellback (150g).
    s.hero(hero).buy("item_orb_of_frost");
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_orb_of_frost");
    assert_eq!(s.player(hero).gold() - g2, 150);
}
