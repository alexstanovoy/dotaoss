//! Non-VScript shop, paid recipe (`item_recipe_yasha`), lock-combine, 10s disassemble grace,
//! and sellback rules for Yasha (`item_yasha`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn yasha_recipe_cost_combine_lock_disassemble_and_sellback() {
    let (mut s, [am]) = TestServer::arena([Seat::rad(HeroId::ANTIMAGE).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(am).at(home).stop();
    s.set_unreliable_gold(am, 5000);

    // Standalone recipe costs exact 550g and grants zero stats.
    let g_pre = s.player(am).gold();
    s.hero(am).buy("item_recipe_yasha");
    assert_eq!(g_pre - s.player(am).gold(), 550);
    assert!(s.view(am).has_item("item_recipe_yasha"));
    assert_eq!(s.view(am).attack_damage, 56);
    assert_eq!(
        s.view(am)
            .try_item("item_recipe_yasha")
            .unwrap()
            .sell_price(),
        Some(550)
    );

    // Lock recipe so components do not auto-combine; unlock triggers combine into Yasha (2000g total).
    s.hero(am)
        .set_combine_lock("item_recipe_yasha", true)
        .buy("item_blade_of_alacrity")
        .buy("item_boots_of_elves");
    assert!(!s.view(am).has_item("item_yasha"));
    s.hero(am).set_combine_lock("item_recipe_yasha", false);
    assert!(s.view(am).has_item("item_yasha"));
    assert!(!s.view(am).has_item("item_recipe_yasha"));
    // Blade of Alacrity (1000) + Band of Elvenskin (450) + Recipe (550) = 2000g.
    assert_eq!(
        s.view(am).try_item("item_yasha").unwrap().sell_price(),
        Some(2000)
    );

    // Within 10s grace: Yasha can be disassembled back into its components + recipe!
    s.advance(2.s());
    s.hero(am).disassemble("item_yasha");
    s.advance(100.ms());
    assert!(!s.view(am).has_item("item_yasha"));
    assert!(s.view(am).has_item("item_blade_of_alacrity"));
    assert!(s.view(am).has_item("item_boots_of_elves"));
    assert!(s.view(am).has_item("item_recipe_yasha"));

    // Unlock to re-combine, wait past 10s -> 50% sellback (1000g) and no longer disassemblable.
    s.hero(am)
        .set_combine_lock("item_blade_of_alacrity", false)
        .set_combine_lock("item_boots_of_elves", false)
        .set_combine_lock("item_recipe_yasha", false);
    assert!(s.view(am).has_item("item_yasha"));
    s.advance(12.s());
    assert_eq!(
        s.view(am).try_item("item_yasha").unwrap().sell_price(),
        Some(1000)
    );
    let slot = s.view(am).slot_of("item_yasha").unwrap();
    s.hero(am)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
    assert!(s.view(am).has_item("item_yasha"));
    let g_pre = s.player(am).gold();
    s.hero(am).sell("item_yasha");
    assert_eq!(s.player(am).gold() - g_pre, 1000);
}
