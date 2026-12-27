//! Non-VScript shop, recipe-combining, lock-combine, and disassemble tests for Bracer
//! (`item_bracer`) + `item_recipe_bracer`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn bracer_recipe_costs_combine_lock_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::EARTHSHAKER), Seat::dire(HeroId::LINA)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(2000);
    s.advance(100.ms());

    // Circlet (155) + Gauntlets (140) + Recipe (210) = 505g total.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_circlet");
    assert_eq!(s.player(hero).gold(), g0 - 155);

    // Lock Circlet so buying Gauntlets + Recipe does NOT auto-combine.
    s.hero(hero).set_combine_lock("item_circlet", true);
    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_gauntlets");
    s.hero(hero).buy("item_recipe_bracer");
    assert_eq!(s.player(hero).gold(), g1 - 350);
    assert!(!s.view(hero).has_item("item_bracer"));
    assert!(s.view(hero).has_item("item_recipe_bracer"));

    // Unlocking Circlet triggers immediate auto-combine into Bracer.
    s.hero(hero).set_combine_lock("item_circlet", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_bracer"));
    assert!(!s.view(hero).has_item("item_recipe_bracer"));

    // Within 10s grace window, Bracer can be disassembled into Circlet + Gauntlets + Recipe.
    s.advance(2.s());
    s.hero(hero).disassemble("item_bracer");
    s.advance(100.ms());
    assert!(!s.view(hero).has_item("item_bracer"));
    assert!(s.view(hero).has_item("item_circlet"));
    assert!(s.view(hero).has_item("item_gauntlets"));
    assert!(s.view(hero).has_item("item_recipe_bracer"));

    // Re-unlock to combine again, then wait past 10s grace: disassemble is now refused.
    s.hero(hero).set_combine_lock("item_circlet", false);
    s.hero(hero).set_combine_lock("item_gauntlets", false);
    s.hero(hero).set_combine_lock("item_recipe_bracer", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_bracer"));

    s.advance(10.5.s());
    let slot = s.view(hero).item_slot("item_bracer");
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
    assert!(s.view(hero).has_item("item_bracer"));

    // Sellback after 10s grace gives 50% of 505g = 252g.
    let gold_before_sell = s.player(hero).gold();
    s.hero(hero).sell("item_bracer");
    assert_eq!(s.player(hero).gold(), gold_before_sell + 252);

    // Standalone recipe bought and sold past 10s refunds 50% of 210g = 105g.
    s.hero(hero).buy("item_recipe_bracer");
    s.advance(10.5.s());
    let gold_before_rec = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_bracer");
    assert_eq!(s.player(hero).gold(), gold_before_rec + 105);
}
