//! Shop economy & sellback tests for `item_gauntlets` (uses `Order::Buy` / gold reads).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn gauntlets_shop_cost_full_refund_and_half_sellback() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::EARTHSHAKER, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(1000);

    // Purchase costs exact 140 gold and grants +60 max HP (20 HP/STR in 7.42a).
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_gauntlets");
    assert_eq!(g0 - s.player(hero).gold(), 140);
    assert_eq!(s.view(hero).max_hp, 700);

    // Sell within 10s grace window refunds 100% (140 gold).
    s.advance(2.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_gauntlets");
    assert_eq!(s.player(hero).gold() - g1, 140);
    assert_eq!(s.view(hero).max_hp, 640);

    // Sell after 10s grace window refunds 50% (70 gold).
    s.hero(hero).buy("item_gauntlets");
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_gauntlets");
    assert_eq!(s.player(hero).gold() - g2, 70);
    assert_eq!(s.view(hero).max_hp, 640);
}
