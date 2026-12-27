//! Non-VScript shop, paid recipe (`item_recipe_lotus_orb`), lock-combine, 10s disassemble grace,
//! and sellback rules for Lotus Orb (`item_lotus_orb`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn lotus_orb_recipe_cost_combine_lock_disassemble_and_sellback() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(home).stop();
    s.set_unreliable_gold(lion, 5000);

    // Standalone recipe costs exact 250g and grants zero stats.
    let g_pre = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_lotus_orb");
    assert_eq!(g_pre - s.player(lion).gold(), 250);
    assert!(s.view(lion).has_item("item_recipe_lotus_orb"));
    assert_eq!(s.view(lion).max_mana, 303);

    // Lock recipe -> buy Perseverance (Ring of Health 700 + Void Stone 700), Platemail (1400),
    // Energy Booster (800) all at Secret Shop -> unlock -> Lotus Orb (3850g total).
    s.hero(lion)
        .set_combine_lock("item_recipe_lotus_orb", true)
        .at(secret)
        .stop();
    s.advance(100.ms());
    s.hero(lion)
        .buy("item_ring_of_health")
        .buy("item_void_stone")
        .buy("item_platemail")
        .buy("item_energy_booster");
    assert!(s.view(lion).has_item("item_pers"));
    assert!(!s.view(lion).has_item("item_lotus_orb"));
    s.hero(lion)
        .set_combine_lock("item_recipe_lotus_orb", false);
    assert!(s.view(lion).has_item("item_lotus_orb"));
    assert_eq!(
        s.view(lion)
            .try_item("item_lotus_orb")
            .unwrap()
            .sell_price(),
        Some(3850)
    );

    // Within 10s grace: disassembles into Perseverance + Platemail + Energy Booster + Recipe.
    s.advance(2.s());
    s.hero(lion).disassemble("item_lotus_orb");
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_pers"));
    assert!(s.view(lion).has_item("item_platemail"));
    assert!(s.view(lion).has_item("item_energy_booster"));
    assert!(s.view(lion).has_item("item_recipe_lotus_orb"));

    // Unlock to re-combine, wait past 10s -> 50% sellback (1925g), disassemble rejected.
    s.hero(lion)
        .set_combine_lock("item_pers", false)
        .set_combine_lock("item_platemail", false)
        .set_combine_lock("item_energy_booster", false)
        .set_combine_lock("item_recipe_lotus_orb", false);
    assert!(s.view(lion).has_item("item_lotus_orb"));
    s.advance(12.s());
    assert_eq!(
        s.view(lion)
            .try_item("item_lotus_orb")
            .unwrap()
            .sell_price(),
        Some(1925)
    );
    let slot = s.view(lion).slot_of("item_lotus_orb").unwrap();
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_lotus_orb");
    assert_eq!(s.player(lion).gold() - g_pre, 1925);
}
