//! Shop economy & sellback tests for `item_chasm_stone` (uses `Order::Buy` / gold reads).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn chasm_stone_shop_cost_full_refund_and_half_sellback() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LINA, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(2000);

    // Purchase costs exact 900 gold.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_chasm_stone");
    assert_eq!(g0 - s.player(hero).gold(), 900);
    assert_eq!(
        s.view(hero)
            .try_item("item_chasm_stone")
            .unwrap()
            .sell_price(),
        Some(900)
    );

    // Sell within 10s refunds 100% (900).
    s.advance(2.s());
    s.hero(hero).sell("item_chasm_stone");
    assert!(!s.view(hero).has_item("item_chasm_stone"));

    // Sell after 10s refunds 50% (450).
    s.hero(hero).buy("item_chasm_stone");
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_chasm_stone")
            .unwrap()
            .sell_price(),
        Some(450)
    );
    s.hero(hero).sell("item_chasm_stone");
    assert!(!s.view(hero).has_item("item_chasm_stone"));
}
