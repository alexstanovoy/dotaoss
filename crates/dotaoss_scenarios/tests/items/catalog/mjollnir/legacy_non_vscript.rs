//! Non-VScript shop cost (5500 g), Secret Shop Hyperstone, lock-combine, disassemble, and sellback
//! tests for Mjollnir (`item_mjollnir`) + `item_recipe_mjollnir`.

use dotaoss_proto::{HeroId, ItemId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn mjollnir_shop_cost_5500_lock_combine_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::EARTHSHAKER), Seat::dire(HeroId::LINA)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(7000);
    s.advance(100.ms());

    // Maelstrom (Mithril Hammer 1600 + Gloves of Haste 450 + Recipe 900 = 2950)
    // + Hyperstone (2000, Secret Shop) + Recipe Mjollnir (550) = 5500g!
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_mithril_hammer")
        .buy("item_gloves")
        .buy("item_recipe_maelstrom");
    let spent_mael = g0 - s.player(hero).gold();
    assert_eq!(spent_mael, 2950);
    assert!(s.view(hero).has_item("item_maelstrom"));
    s.hero(hero).set_combine_lock("item_maelstrom", true);

    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_mjollnir");
    let spent_rec = g1 - s.player(hero).gold();
    assert_eq!(spent_rec, 550);

    s.hero(hero).at(secret);
    s.advance(100.ms());
    let g_sec = s.player(hero).gold();
    s.hero(hero).buy("item_hyperstone");
    let spent_hyper = g_sec - s.player(hero).gold();
    assert_eq!(spent_hyper, 2000);
    assert_eq!(spent_mael + spent_rec + spent_hyper, 5500);
    assert!(!s.view(hero).has_item(ItemId::MJOLLNIR));

    // Unlock Maelstrom -> auto-combines into Mjollnir.
    s.hero(hero).set_combine_lock("item_maelstrom", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item(ItemId::MJOLLNIR));

    // Disassemble within 10s grace succeeds; past 10s refused; 50% sellback = 2750g + 275g recipe.
    s.advance(2.s());
    s.hero(hero).disassemble(ItemId::MJOLLNIR);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_maelstrom"));
    assert!(s.view(hero).has_item("item_hyperstone"));
    assert!(s.view(hero).has_item("item_recipe_mjollnir"));

    s.hero(hero).set_combine_lock("item_maelstrom", false);
    s.hero(hero).set_combine_lock("item_hyperstone", false);
    s.hero(hero).set_combine_lock("item_recipe_mjollnir", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item(ItemId::MJOLLNIR));

    s.advance(10.1.s());
    let slot = s.view(hero).item_slot(ItemId::MJOLLNIR);
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();

    let g_sell = s.player(hero).gold();
    s.hero(hero).sell(ItemId::MJOLLNIR);
    assert_eq!(s.player(hero).gold(), g_sell + 2750);

    s.hero(hero).at(fountain);
    s.advance(100.ms());
    s.hero(hero).buy("item_recipe_mjollnir");
    s.advance(10.1.s());
    let g_rsell = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_mjollnir");
    assert_eq!(s.player(hero).gold(), g_rsell + 275);
}
