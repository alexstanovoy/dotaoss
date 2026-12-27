//! Economy, recipe cost, sellback, and disassemble-window tests for Gleipnir
//! (`item_gungir`, `item_recipe_gungir`).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn gungir_shop_recipe_cost_sellback_and_disassemble_window() {
    // Recipe: item_rod_of_atos (2250: staff 1000 + vitality_booster 1000 [Secret] + recipe 250) +
    //         item_point_booster (1200 [Secret]) + item_chasm_stone (900) +
    //         item_recipe_gungir (300) = 4650.
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1).gold(10000)])
        .at_game_time(1)
        .passive()
        .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);

    // Buy fountain parts first right at t=0 (before first passive gold tick): 1000+250+900+300 = 2450g.
    s.hero(lion).at(fountain);
    let g0 = s.player(lion).gold();
    s.hero(lion)
        .buy("item_staff_of_wizardry")
        .buy("item_recipe_rod_of_atos")
        .buy("item_chasm_stone")
        .buy("item_recipe_gungir");
    assert_eq!(g0 - s.player(lion).gold(), 2450);

    // Buy Secret Shop boosters (1200 + 1000 = 2200g -> total 4650g) -> auto-combines to Gleipnir!
    s.hero(lion).at(secret);
    s.advance(250.ms());
    let g1 = s.player(lion).gold();
    s.hero(lion)
        .buy("item_point_booster")
        .buy("item_vitality_booster");
    assert_eq!(g1 - s.player(lion).gold(), 2200);
    assert!(s.view(lion).has_item("item_gungir"));

    s.hero(lion).at(fountain);

    // Within 10s grace window: disassembling returns Rod of Atos + Point Booster + Chasm Stone + Recipe.
    s.hero(lion).disassemble("item_gungir");
    assert!(!s.view(lion).has_item("item_gungir"));
    assert!(s.view(lion).has_item("item_rod_of_atos"));
    assert!(s.view(lion).has_item("item_point_booster"));
    assert!(s.view(lion).has_item("item_chasm_stone"));
    assert!(s.view(lion).has_item("item_recipe_gungir"));

    // Unlock to re-combine, wait past 10s grace -> cannot disassemble, sells for 50% (2325g).
    s.hero(lion)
        .set_combine_lock("item_rod_of_atos", false)
        .set_combine_lock("item_point_booster", false)
        .set_combine_lock("item_chasm_stone", false)
        .set_combine_lock("item_recipe_gungir", false);
    assert!(s.view(lion).has_item("item_gungir"));

    s.advance(11.s());
    s.hero(lion)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_sell = s.player(lion).gold();
    s.hero(lion).sell("item_gungir");
    assert_eq!(s.player(lion).gold() - g_sell, 2325);
}
