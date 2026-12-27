//! Economy, recipe cost, sellback, and disassemble-window tests for Starforge
//! (`item_starforge`, `item_recipe_starforge`).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn starforge_shop_recipe_cost_sellback_and_disassemble_window() {
    // Recipe: item_meteor_hammer (2750) + item_ultimate_orb (2800, Secret Shop) +
    //         item_recipe_starforge (450) = 6000.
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
        .buy("item_meteor_hammer")
        .buy("item_recipe_starforge");
    assert_eq!(g1 - s.player(lion).gold(), 3200);
    assert!(s.view(lion).has_item("item_starforge"));

    // Within 10s grace window: disassembling returns Meteor Hammer + Ultimate Orb + Recipe.
    s.hero(lion).disassemble("item_starforge");
    assert!(!s.view(lion).has_item("item_starforge"));
    assert!(s.view(lion).has_item("item_meteor_hammer"));
    assert!(s.view(lion).has_item("item_ultimate_orb"));
    assert!(s.view(lion).has_item("item_recipe_starforge"));

    // Unlock to re-combine, wait past 10s grace -> cannot disassemble, sells for 50% (3000g).
    s.hero(lion)
        .set_combine_lock("item_meteor_hammer", false)
        .set_combine_lock("item_ultimate_orb", false)
        .set_combine_lock("item_recipe_starforge", false);
    assert!(s.view(lion).has_item("item_starforge"));

    s.advance(11.s());
    s.hero(lion)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_sell = s.player(lion).gold();
    s.hero(lion).sell("item_starforge");
    assert_eq!(s.player(lion).gold() - g_sell, 3000);
}
