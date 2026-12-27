//! Non-VScript multi-tier upgrade cost (4500 g = Boots 500 + Recipe 2000 -> BoT1 + Recipe 2000 -> BoT2),
//! lock-combine, disassemble, and sellback tests for Boots of Travel 2 (`item_travel_boots_2`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn travel_boots_2_multi_tier_cost_4500_lock_combine_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::EARTHSHAKER), Seat::dire(HeroId::LINA)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(6000);
    s.advance(100.ms());

    // Tier 1: Boots of Speed (500) + Recipe Travel Boots (2000) = 2500g -> item_travel_boots.
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_boots")
        .buy("item_recipe_travel_boots");
    let spent_t1 = g0 - s.player(hero).gold();
    assert_eq!(spent_t1, 2500);
    assert!(s.view(hero).has_item("item_travel_boots"));

    // Lock BoT1, buy 2nd Recipe Travel Boots (2000g) -> does not combine until unlocked!
    s.hero(hero).set_combine_lock("item_travel_boots", true);
    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_travel_boots");
    let spent_t2 = g1 - s.player(hero).gold();
    assert_eq!(spent_t2, 2000);
    assert_eq!(spent_t1 + spent_t2, 4500);
    assert!(!s.view(hero).has_item("item_travel_boots_2"));

    // Unlock BoT1 -> upgrades into item_travel_boots_2!
    s.hero(hero).set_combine_lock("item_travel_boots", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_travel_boots_2"));

    // Disassemble within 10s grace splits back into item_travel_boots + item_recipe_travel_boots!
    s.advance(2.s());
    s.hero(hero).disassemble("item_travel_boots_2");
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_travel_boots"));
    assert!(s.view(hero).has_item("item_recipe_travel_boots"));

    s.hero(hero).set_combine_lock("item_travel_boots", false);
    s.hero(hero)
        .set_combine_lock("item_recipe_travel_boots", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_travel_boots_2"));

    // Past 10s grace: disassemble refused, 50% sellback = 2250g.
    s.advance(10.3.s());
    let slot = s.view(hero).item_slot("item_travel_boots_2");
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();

    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_travel_boots_2");
    assert_eq!(s.player(hero).gold(), g_sell + 2250);
}
