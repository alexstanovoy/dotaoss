//! Non-VScript shop economy & disassembly tests for Pavise
//! (`item_pavise` + `item_recipe_pavise`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold/sellback accounting, and `Order::Disassemble` are
//! not replayable in VScript oracle.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn pavise_shop_recipe_cost_sellback_and_disassemble_window() {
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

    // Exact sum: Wizard Hat (250) + Fluffy Hat (250) + Ring of Protection (175) + Recipe (575) = 1250g.
    let before = s.player(lion).gold();
    s.hero(lion)
        .buy("item_wizard_hat")
        .buy("item_fluffy_hat")
        .buy("item_ring_of_protection")
        .buy("item_recipe_pavise");
    assert!(s.view(lion).has_item("item_pavise"));
    assert_eq!(before - s.player(lion).gold(), 1250);

    // Disassemble within 10s grace window returns all 4 parts (combine-locked).
    s.hero(lion).disassemble("item_pavise");
    assert!(!s.view(lion).has_item("item_pavise"));
    assert!(s.view(lion).has_item("item_wizard_hat"));
    assert!(s.view(lion).has_item("item_fluffy_hat"));
    assert!(s.view(lion).has_item("item_ring_of_protection"));
    assert!(s.view(lion).has_item("item_recipe_pavise"));

    // Unlock to re-combine, wait >10s -> disassembly refused & 50% sellback = 625g.
    s.hero(lion)
        .set_combine_lock("item_wizard_hat", false)
        .set_combine_lock("item_fluffy_hat", false)
        .set_combine_lock("item_ring_of_protection", false)
        .set_combine_lock("item_recipe_pavise", false);
    assert!(s.view(lion).has_item("item_pavise"));
    s.advance(11.s());
    s.hero(lion)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let before_sell = s.player(lion).gold();
    s.hero(lion).sell("item_pavise");
    assert_eq!(s.player(lion).gold() - before_sell, 625);
}
