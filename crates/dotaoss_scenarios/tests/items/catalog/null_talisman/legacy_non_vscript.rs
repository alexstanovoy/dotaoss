//! Non-VScript shop, recipe-combining, lock-combine, and disassemble tests for Null Talisman
//! (`item_null_talisman`) + `item_recipe_null_talisman`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn null_talisman_recipe_costs_combine_lock_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(2000);
    s.advance(100.ms());

    // Circlet (155) + Mantle (140) + Recipe (210) = 505g total.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_circlet");
    assert_eq!(s.player(hero).gold(), g0 - 155);

    s.hero(hero).set_combine_lock("item_circlet", true);
    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_mantle");
    s.hero(hero).buy("item_recipe_null_talisman");
    assert_eq!(s.player(hero).gold(), g1 - 350);
    assert!(!s.view(hero).has_item("item_null_talisman"));

    // Unlocking combines immediately.
    s.hero(hero).set_combine_lock("item_circlet", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_null_talisman"));
    assert!(!s.view(hero).has_item("item_recipe_null_talisman"));

    // Disassemble within 10s grace succeeds; past 10s fails.
    s.advance(2.s());
    s.hero(hero).disassemble("item_null_talisman");
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_circlet"));
    assert!(s.view(hero).has_item("item_mantle"));
    assert!(s.view(hero).has_item("item_recipe_null_talisman"));

    s.hero(hero).set_combine_lock("item_circlet", false);
    s.hero(hero).set_combine_lock("item_mantle", false);
    s.hero(hero)
        .set_combine_lock("item_recipe_null_talisman", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_null_talisman"));

    s.advance(10.5.s());
    let slot = s.view(hero).item_slot("item_null_talisman");
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();

    // 50% sellback of Null Talisman = 252g; standalone recipe = 105g.
    let g = s.player(hero).gold();
    s.hero(hero).sell("item_null_talisman");
    assert_eq!(s.player(hero).gold(), g + 252);

    s.hero(hero).buy("item_recipe_null_talisman");
    s.advance(10.5.s());
    let gr = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_null_talisman");
    assert_eq!(s.player(hero).gold(), gr + 105);
}
