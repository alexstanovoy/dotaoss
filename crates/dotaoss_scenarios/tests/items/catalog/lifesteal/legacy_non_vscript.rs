//! Non-VScript shop economy tests for Morbid Mask (`item_lifesteal`).
//!
//! Kept separate because `Order::Buy` and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn lifesteal_home_shop_cost_refund_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::ANTIMAGE, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(5_000);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_lifesteal");
    assert_eq!(g0 - s.player(hero).gold(), 900);
    assert!(s.view(hero).has_item("item_lifesteal"));

    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_lifesteal");
    assert_eq!(s.player(hero).gold() - g1, 900);

    s.hero(hero).buy("item_lifesteal");
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_lifesteal");
    assert_eq!(s.player(hero).gold() - g2, 450);
}
