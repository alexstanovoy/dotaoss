//! Economy, recipe cost, sellback, and disassemble-window tests for Ethereal Blade
//! (`item_ethereal_blade`, `item_recipe_ethereal_blade`).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn ethereal_blade_shop_recipe_cost_sellback_and_disassemble_window() {
    // Recipe: item_ultimate_orb (2800, Secret Shop) + item_ghost (1500) +
    //         item_recipe_ethereal_blade (900) = 5200.
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1).gold(10000)])
        .at_game_time(1)
        .passive()
        .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);

    s.hero(lion).at(secret);
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_ultimate_orb");
    assert_eq!(g0 - s.player(lion).gold(), 2800);

    s.hero(lion).at(fountain);
    let g1 = s.player(lion).gold();
    s.hero(lion)
        .buy("item_ghost")
        .buy("item_recipe_ethereal_blade");
    assert_eq!(g1 - s.player(lion).gold(), 2400);
    assert!(s.view(lion).has_item("item_ethereal_blade"));

    // Within 10s grace window: disassembling returns Ultimate Orb + Ghost Scepter + Recipe!
    s.hero(lion).disassemble("item_ethereal_blade");
    assert!(!s.view(lion).has_item("item_ethereal_blade"));
    assert!(s.view(lion).has_item("item_ultimate_orb"));
    assert!(s.view(lion).has_item("item_ghost"));
    assert!(s.view(lion).has_item("item_recipe_ethereal_blade"));

    // Unlock to re-combine, wait past 10s grace -> cannot disassemble, sells for 50% (2600g).
    s.hero(lion)
        .set_combine_lock("item_ultimate_orb", false)
        .set_combine_lock("item_ghost", false)
        .set_combine_lock("item_recipe_ethereal_blade", false);
    assert!(s.view(lion).has_item("item_ethereal_blade"));

    s.advance(11.s());
    s.hero(lion)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_sell = s.player(lion).gold();
    s.hero(lion).sell("item_ethereal_blade");
    assert_eq!(s.player(lion).gold() - g_sell, 2600);
}
