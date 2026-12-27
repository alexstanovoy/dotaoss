//! Shop cost (Ring of Tarrasque 1700 + Cloak 900 + Shawl 450 + Recipe 675 = 3725g), lock-combine,
//! disassemble grace, and standalone recipe sellback tests for `item_pipe` + `item_recipe_pipe`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn pipe_shop_recipe_cost_combine_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(10_000);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_shawl");
    assert_eq!(g0 - s.player(hero).gold(), 450);
    s.hero(hero).set_combine_lock("item_shawl", true);

    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_cloak");
    assert_eq!(g1 - s.player(hero).gold(), 900);

    // Ring of Tarrasque (1700) is a Secret Shop item!
    s.hero(hero).at(secret);
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_ring_of_tarrasque");
    assert_eq!(g2 - s.player(hero).gold(), 1700);

    s.hero(hero).at(home);
    let g3 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_pipe");
    assert_eq!(g3 - s.player(hero).gold(), 675);
    assert!(!s.view(hero).has_item("item_pipe"));

    s.hero(hero).set_combine_lock("item_shawl", false);
    s.wait_for_item(hero, "item_pipe", 1.s());
    assert_eq!(
        s.view(hero).try_item("item_pipe").unwrap().sell_price(),
        Some(3725)
    );

    s.advance(2.s());
    s.hero(hero).disassemble("item_pipe");
    s.wait_for_item_gone(hero, "item_pipe", 1.s());
    assert!(s.view(hero).has_item("item_ring_of_tarrasque"));
    assert!(s.view(hero).has_item("item_cloak"));
    assert!(s.view(hero).has_item("item_shawl"));
    assert!(s.view(hero).has_item("item_recipe_pipe"));

    s.hero(hero)
        .set_combine_lock("item_ring_of_tarrasque", false)
        .set_combine_lock("item_cloak", false)
        .set_combine_lock("item_shawl", false)
        .set_combine_lock("item_recipe_pipe", false);
    s.wait_for_item(hero, "item_pipe", 1.s());
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_pipe");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero).try_item("item_pipe").unwrap().sell_price(),
        Some(1862)
    );
    s.hero(hero).sell("item_pipe");

    // Standalone recipe: 675 within 10s, 337 after 10s.
    s.hero(hero).buy("item_recipe_pipe");
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_pipe")
            .unwrap()
            .sell_price(),
        Some(675)
    );
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_pipe")
            .unwrap()
            .sell_price(),
        Some(337)
    );
}
