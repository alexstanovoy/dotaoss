//! Non-VScript shop economy & disassembly tests for Glimmer Cape
//! (`item_glimmer_cape` + `item_recipe_glimmer_cape`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold/sellback accounting, and `Order::Disassemble` are
//! not replayable in the VScript oracle.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn glimmer_cape_shop_recipe_cost_sellback_and_disassemble_window() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).gold(5000),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .at_game_time(1)
    .passive()
    .build();

    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(fpos);
    s.set_unreliable_gold(lion, 5000);

    // Exact sum: Shadow Amulet (900) + Shawl (450) + Recipe (800) = 2150 gold.
    let before = s.player(lion).gold();
    s.hero(lion)
        .buy("item_shadow_amulet")
        .buy("item_shawl")
        .buy("item_recipe_glimmer_cape");
    assert!(s.view(lion).has_item("item_glimmer_cape"));
    assert_eq!(before - s.player(lion).gold(), 2150);

    // Within 10s grace window: disassembles into components + recipe (combine-locked).
    s.hero(lion).disassemble("item_glimmer_cape");
    assert!(!s.view(lion).has_item("item_glimmer_cape"));
    assert!(s.view(lion).has_item("item_shadow_amulet"));
    assert!(s.view(lion).has_item("item_shawl"));
    assert!(s.view(lion).has_item("item_recipe_glimmer_cape"));

    // Unlock to re-combine, wait >10s -> disassembly refused & 50% sellback = 1075g.
    s.hero(lion)
        .set_combine_lock("item_shadow_amulet", false)
        .set_combine_lock("item_shawl", false)
        .set_combine_lock("item_recipe_glimmer_cape", false);
    assert!(s.view(lion).has_item("item_glimmer_cape"));
    s.advance(11.s());
    s.hero(lion)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let before_sell = s.player(lion).gold();
    s.hero(lion).sell("item_glimmer_cape");
    assert_eq!(s.player(lion).gold() - before_sell, 1075);
}
