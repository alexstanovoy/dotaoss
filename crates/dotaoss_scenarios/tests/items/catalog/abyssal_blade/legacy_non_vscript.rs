//! Non-VScript shop, paid-recipe (`item_recipe_abyssal_blade`), combine-lock, disassemble, and
//! sellback parity tests for Abyssal Blade (`item_abyssal_blade`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn abyssal_blade_recipe_cost_combine_lock_disassemble_and_sellback() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE).level(1)])
        .at_game_time(10)
        .passive()
        .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(axe).at(home).stop();
    s.set_unreliable_gold(axe, 15_000);

    // 1. Standalone paid recipe: 1275g, non-activatable, 50% sellback (637g) after 10s grace.
    let g0 = s.player(axe).gold();
    s.hero(axe).buy("item_recipe_abyssal_blade");
    assert_eq!(g0 - s.player(axe).gold(), 1275);
    assert_eq!(
        s.view(axe)
            .try_item("item_recipe_abyssal_blade")
            .unwrap()
            .sell_price(),
        Some(1275)
    );
    s.hero(axe)
        .try_use_item("item_recipe_abyssal_blade")
        .expect_any_rejected();
    s.advance(10.5.s());
    assert_eq!(
        s.view(axe)
            .try_item("item_recipe_abyssal_blade")
            .unwrap()
            .sell_price(),
        Some(637)
    );
    s.hero(axe).sell("item_recipe_abyssal_blade");

    // 2. Lock-combine prevents auto-combine when recipe is bought; unlocking auto-combines!
    s.hero(axe).item("item_basher").item("item_dragon_lance");
    s.advance(100.ms());
    s.hero(axe).set_combine_lock("item_basher", true);
    s.hero(axe).buy("item_recipe_abyssal_blade");
    assert!(!s.view(axe).has_item("item_abyssal_blade"));
    assert!(s.view(axe).has_item("item_recipe_abyssal_blade"));

    s.hero(axe).set_combine_lock("item_basher", false);
    assert!(s.view(axe).has_item("item_abyssal_blade"));
    assert!(!s.view(axe).has_item("item_recipe_abyssal_blade"));

    // 3. Disassemble within 10s grace succeeds and returns locked components + recipe;
    //    re-combining and waiting past 10s rejects disassemble and drops sell_price to 3075g (50% of 6150g).
    s.hero(axe).disassemble("item_abyssal_blade");
    s.advance(100.ms());
    assert!(!s.view(axe).has_item("item_abyssal_blade"));
    assert!(s.view(axe).has_item("item_basher"));
    assert!(s.view(axe).has_item("item_dragon_lance"));
    assert!(s.view(axe).has_item("item_recipe_abyssal_blade"));

    s.hero(axe)
        .set_combine_lock("item_basher", false)
        .set_combine_lock("item_dragon_lance", false)
        .set_combine_lock("item_recipe_abyssal_blade", false);
    assert!(s.view(axe).has_item("item_abyssal_blade"));

    s.advance(10.5.s());
    assert_eq!(
        s.view(axe)
            .try_item("item_abyssal_blade")
            .unwrap()
            .sell_price(),
        Some(3075)
    );
    let slot = s.view(axe).slot_of("item_abyssal_blade").unwrap();
    s.hero(axe)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
}
