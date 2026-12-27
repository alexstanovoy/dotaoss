//! Shop economy & sellback tests for `item_staff_of_wizardry` (uses `Order::Buy` / gold reads).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn staff_of_wizardry_shop_cost_full_refund_and_half_sellback() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(2000);

    // Purchase costs exact 1000 gold and raises max mana 303 -> 423.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_staff_of_wizardry");
    assert_eq!(g0 - s.player(hero).gold(), 1000);
    assert_eq!(s.view(hero).max_mana, 423);

    // Sell within 10s refunds 100% (1000 gold).
    s.advance(2.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_staff_of_wizardry");
    assert_eq!(s.player(hero).gold() - g1, 1000);
    assert_eq!(s.view(hero).max_mana, 303);

    // Sell after 10s refunds 50% (500 gold).
    s.hero(hero).buy("item_staff_of_wizardry");
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_staff_of_wizardry");
    assert_eq!(s.player(hero).gold() - g2, 500);
    assert_eq!(s.view(hero).max_mana, 303);
}
