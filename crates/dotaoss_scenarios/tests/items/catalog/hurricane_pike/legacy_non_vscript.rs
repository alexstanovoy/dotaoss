//! Non-VScript shop cost (4550 g), lock-combine, disassemble, and sellback tests for
//! Hurricane Pike (`item_hurricane_pike`) + `item_recipe_hurricane_pike`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn hurricane_pike_shop_cost_4550_lock_combine_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::SNIPER), Seat::dire(HeroId::LINA)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(6000);
    s.advance(100.ms());

    // Force Staff (Staff of Wizardry 1000 + Fluffy Hat 250 + Recipe 950 = 2200)
    // + Dragon Lance (Blade of Alacrity 1000 + Belt of Strength 450 + Recipe 550 = 2000)
    // + Recipe Hurricane Pike (350) = 4550g.
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_staff_of_wizardry")
        .buy("item_fluffy_hat")
        .buy("item_recipe_force_staff");
    let spent_force = g0 - s.player(hero).gold();
    assert_eq!(spent_force, 2200);
    assert!(s.view(hero).has_item("item_force_staff"));
    s.hero(hero).set_combine_lock("item_force_staff", true);

    let g1 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_blade_of_alacrity")
        .buy("item_belt_of_strength")
        .buy("item_recipe_dragon_lance")
        .buy("item_recipe_hurricane_pike");
    let spent_rest = g1 - s.player(hero).gold();
    assert_eq!(spent_rest, 2350);
    assert_eq!(spent_force + spent_rest, 4550);
    assert!(s.view(hero).has_item("item_dragon_lance"));
    assert!(!s.view(hero).has_item("item_hurricane_pike"));

    // Unlock Force Staff -> combines into Hurricane Pike.
    s.hero(hero).set_combine_lock("item_force_staff", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_hurricane_pike"));

    // Disassemble within 10s grace succeeds; past 10s refused; 50% sellback = 2275g + 175g recipe.
    s.advance(2.s());
    s.hero(hero).disassemble("item_hurricane_pike");
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_force_staff"));
    assert!(s.view(hero).has_item("item_dragon_lance"));
    assert!(s.view(hero).has_item("item_recipe_hurricane_pike"));

    s.hero(hero).set_combine_lock("item_force_staff", false);
    s.hero(hero).set_combine_lock("item_dragon_lance", false);
    s.hero(hero)
        .set_combine_lock("item_recipe_hurricane_pike", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_hurricane_pike"));

    s.advance(10.1.s());
    let slot = s.view(hero).item_slot("item_hurricane_pike");
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();

    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_hurricane_pike");
    assert_eq!(s.player(hero).gold(), g_sell + 2275);

    s.hero(hero).buy("item_recipe_hurricane_pike");
    s.advance(10.1.s());
    let g_rec = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_hurricane_pike");
    assert_eq!(s.player(hero).gold(), g_rec + 175);
}
