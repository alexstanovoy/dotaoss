//! Non-VScript shop economy, disassembly, and combine-lock tests for Falcon Blade
//! (`item_falcon_blade` + `item_recipe_falcon_blade`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold/sellback accounting, `Order::Disassemble`, and
//! `Order::SetCombineLock` are not replayable in the VScript oracle.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn falcon_blade_shop_recipe_cost_sellback_disassemble_window_and_combine_lock() {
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

    // 1. Exact sum of components + recipe: 450 + 250 + 175 + 250 = 1125 gold.
    let before = s.player(lion).gold();
    s.hero(lion)
        .buy("item_blades_of_attack")
        .buy("item_fluffy_hat")
        .buy("item_sobi_mask")
        .buy("item_recipe_falcon_blade");
    assert!(s.view(lion).has_item("item_falcon_blade"));
    assert_eq!(before - s.player(lion).gold(), 1125);

    // 2. Disassemble within 10s grace window returns all 3 components + recipe (combine-locked).
    s.hero(lion).disassemble("item_falcon_blade");
    assert!(!s.view(lion).has_item("item_falcon_blade"));
    assert!(s.view(lion).has_item("item_blades_of_attack"));
    assert!(s.view(lion).has_item("item_fluffy_hat"));
    assert!(s.view(lion).has_item("item_sobi_mask"));
    assert!(s.view(lion).has_item("item_recipe_falcon_blade"));

    // Unlocking all parts re-combines into Falcon Blade.
    s.hero(lion)
        .set_combine_lock("item_blades_of_attack", false)
        .set_combine_lock("item_fluffy_hat", false)
        .set_combine_lock("item_sobi_mask", false)
        .set_combine_lock("item_recipe_falcon_blade", false);
    assert!(s.view(lion).has_item("item_falcon_blade"));

    // 3. Sell within 10s post-horn full-refund window -> +1125g.
    let before_full = s.player(lion).gold();
    s.hero(lion).sell("item_falcon_blade");
    assert_eq!(s.player(lion).gold() - before_full, 1125);

    // 4. Direct buy, wait >10s -> disassembly refused (DisassembleRule::Window) & 50% sellback = 562g.
    s.hero(lion).buy("item_falcon_blade");
    s.advance(11.s());
    s.hero(lion)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    assert!(s.view(lion).has_item("item_falcon_blade"));
    let before_half = s.player(lion).gold();
    s.hero(lion).sell("item_falcon_blade");
    assert_eq!(s.player(lion).gold() - before_half, 562);
}
