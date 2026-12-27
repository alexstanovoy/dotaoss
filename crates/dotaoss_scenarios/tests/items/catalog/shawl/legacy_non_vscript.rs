//! Shop economy & sellback tests for `item_shawl` (uses `Order::Buy` / gold reads).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn shawl_shop_cost_full_refund_and_half_sellback() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(1000);

    // Purchase costs exact 450 gold.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_shawl");
    assert_eq!(g0 - s.player(hero).gold(), 450);
    assert_eq!(
        s.view(hero).try_item("item_shawl").unwrap().sell_price(),
        Some(450)
    );

    // Sell within 10s refunds 100% (450 gold).
    s.advance(2.s());
    assert_eq!(
        s.view(hero).try_item("item_shawl").unwrap().sell_price(),
        Some(450)
    );
    s.hero(hero).sell("item_shawl");
    assert!(!s.view(hero).has_item("item_shawl"));

    // Sell after 10s refunds 50% (225 gold).
    s.hero(hero).buy("item_shawl");
    s.advance(11.s());
    assert_eq!(
        s.view(hero).try_item("item_shawl").unwrap().sell_price(),
        Some(225)
    );
    s.hero(hero).sell("item_shawl");
    assert!(!s.view(hero).has_item("item_shawl"));
}
