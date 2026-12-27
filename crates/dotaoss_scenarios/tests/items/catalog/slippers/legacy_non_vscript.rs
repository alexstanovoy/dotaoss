//! Shop economy & sellback tests for `item_slippers` (uses `Order::Buy` / gold reads).

use dotaoss_proto::{Fixed, HeroId, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn slippers_shop_cost_full_refund_and_half_sellback() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::SNIPER, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(1000);

    // Purchase costs exact 140 gold and raises armor 4.5 -> 5.0.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_slippers");
    assert_eq!(g0 - s.player(hero).gold(), 140);
    assert_eq!(s.view(hero).armor, Fixed::from_int(5));

    // Sell within 10s refunds 100% (140 gold).
    s.advance(2.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_slippers");
    assert_eq!(s.player(hero).gold() - g1, 140);
    assert_eq!(s.view(hero).armor, Fixed::from_ratio(9, 2));

    // Sell after 10s refunds 50% (70 gold).
    s.hero(hero).buy("item_slippers");
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_slippers");
    assert_eq!(s.player(hero).gold() - g2, 70);
    assert_eq!(s.view(hero).armor, Fixed::from_ratio(9, 2));
}
