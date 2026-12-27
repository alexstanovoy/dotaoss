//! Economy, recipe cost, sellback, and disassemble-window tests for Witch Blade
//! (`item_witch_blade`, `item_recipe_witch_blade`).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn witch_blade_shop_recipe_cost_sellback_and_disassemble_window() {
    // Recipe: item_oblivion_staff (1625) + item_chainmail (500) +
    //         item_recipe_witch_blade (650) = 2775.
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1).gold(5000)])
        .at_game_time(1)
        .passive()
        .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(fountain);

    let g0 = s.player(lion).gold();
    s.hero(lion)
        .buy("item_oblivion_staff")
        .buy("item_chainmail")
        .buy("item_recipe_witch_blade");
    assert_eq!(g0 - s.player(lion).gold(), 2775);
    assert!(s.view(lion).has_item("item_witch_blade"));

    // Within 10s grace window: disassembling returns Oblivion Staff + Chainmail + Recipe.
    s.hero(lion).disassemble("item_witch_blade");
    assert!(!s.view(lion).has_item("item_witch_blade"));
    assert!(s.view(lion).has_item("item_oblivion_staff"));
    assert!(s.view(lion).has_item("item_chainmail"));
    assert!(s.view(lion).has_item("item_recipe_witch_blade"));

    // Unlock to re-combine, wait past 10s grace -> cannot disassemble, sells for 50% (1387g).
    s.hero(lion)
        .set_combine_lock("item_oblivion_staff", false)
        .set_combine_lock("item_chainmail", false)
        .set_combine_lock("item_recipe_witch_blade", false);
    assert!(s.view(lion).has_item("item_witch_blade"));

    s.advance(11.s());
    s.hero(lion)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_sell = s.player(lion).gold();
    s.hero(lion).sell("item_witch_blade");
    assert_eq!(s.player(lion).gold() - g_sell, 1387);
}
