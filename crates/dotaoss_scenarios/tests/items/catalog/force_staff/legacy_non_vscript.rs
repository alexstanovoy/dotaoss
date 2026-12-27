//! Non-VScript shop, paid recipe (`item_recipe_force_staff`), lock-combine, 10s disassemble grace,
//! and sellback rules for Force Staff (`item_force_staff`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn force_staff_recipe_cost_combine_lock_disassemble_and_sellback() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(home).stop();
    s.set_unreliable_gold(lion, 4000);

    // Standalone recipe costs exact 950g and grants zero stats.
    let g_pre = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_force_staff");
    assert_eq!(g_pre - s.player(lion).gold(), 950);
    assert!(s.view(lion).has_item("item_recipe_force_staff"));
    assert_eq!(s.view(lion).max_hp, 560);

    // Lock recipe -> buy Staff of Wizardry (1000) + Fluffy Hat (250) at Home Shop -> unlock -> Force Staff (2200g).
    s.hero(lion)
        .set_combine_lock("item_recipe_force_staff", true)
        .buy("item_staff_of_wizardry")
        .buy("item_fluffy_hat");
    assert!(!s.view(lion).has_item("item_force_staff"));
    s.hero(lion)
        .set_combine_lock("item_recipe_force_staff", false);
    assert!(s.view(lion).has_item("item_force_staff"));
    assert_eq!(
        s.view(lion)
            .try_item("item_force_staff")
            .unwrap()
            .sell_price(),
        Some(2200)
    );

    // Within 10s grace: disassembles into Staff + Fluffy Hat + Recipe.
    s.advance(2.s());
    s.hero(lion).disassemble("item_force_staff");
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_staff_of_wizardry"));
    assert!(s.view(lion).has_item("item_fluffy_hat"));
    assert!(s.view(lion).has_item("item_recipe_force_staff"));

    // Unlock to re-combine, wait past 10s -> 50% sellback (1100g), disassemble rejected.
    s.hero(lion)
        .set_combine_lock("item_staff_of_wizardry", false)
        .set_combine_lock("item_fluffy_hat", false)
        .set_combine_lock("item_recipe_force_staff", false);
    assert!(s.view(lion).has_item("item_force_staff"));
    s.advance(12.s());
    assert_eq!(
        s.view(lion)
            .try_item("item_force_staff")
            .unwrap()
            .sell_price(),
        Some(1100)
    );
    let slot = s.view(lion).slot_of("item_force_staff").unwrap();
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_force_staff");
    assert_eq!(s.player(lion).gold() - g_pre, 1100);
}
