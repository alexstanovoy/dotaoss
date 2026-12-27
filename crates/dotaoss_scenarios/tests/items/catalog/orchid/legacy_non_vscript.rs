//! Shop cost (Oblivion Staff 1625 + Claymore 1350 + Recipe 300 = 3275g), lock-combine,
//! disassemble grace, and standalone recipe sellback tests for `item_orchid` + `item_recipe_orchid`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn orchid_shop_recipe_cost_combine_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(10_000);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_claymore");
    assert_eq!(g0 - s.player(hero).gold(), 1350);
    s.hero(hero).set_combine_lock("item_claymore", true);

    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_oblivion_staff");
    assert_eq!(g1 - s.player(hero).gold(), 1625);

    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_orchid");
    assert_eq!(g2 - s.player(hero).gold(), 300);
    assert!(!s.view(hero).has_item("item_orchid"));

    s.hero(hero).set_combine_lock("item_claymore", false);
    s.wait_for_item(hero, "item_orchid", 1.s());
    assert_eq!(
        s.view(hero).try_item("item_orchid").unwrap().sell_price(),
        Some(3275)
    );

    s.advance(2.s());
    s.hero(hero).disassemble("item_orchid");
    s.wait_for_item_gone(hero, "item_orchid", 1.s());
    assert!(s.view(hero).has_item("item_oblivion_staff"));
    assert!(s.view(hero).has_item("item_claymore"));
    assert!(s.view(hero).has_item("item_recipe_orchid"));

    s.hero(hero)
        .set_combine_lock("item_oblivion_staff", false)
        .set_combine_lock("item_claymore", false)
        .set_combine_lock("item_recipe_orchid", false);
    s.wait_for_item(hero, "item_orchid", 1.s());
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_orchid");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero).try_item("item_orchid").unwrap().sell_price(),
        Some(1637)
    );
    s.hero(hero).sell("item_orchid");

    // Standalone recipe: 300 within 10s, 150 after 10s.
    s.hero(hero).buy("item_recipe_orchid");
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_orchid")
            .unwrap()
            .sell_price(),
        Some(300)
    );
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_orchid")
            .unwrap()
            .sell_price(),
        Some(150)
    );
}
