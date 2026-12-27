//! Non-VScript shop economy & disassembly tests for Tranquil Boots (`item_tranquil_boots`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold/sellback accounting, and `Order::Disassemble` are
//! not replayable in the VScript oracle.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn tranquil_boots_shop_cost_sellback_and_disassemble_window() {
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

    // Component sum: Boots (500) + Wind Lace (225) + Ring of Regen (175) = 900g exact!
    let before = s.player(lion).gold();
    s.hero(lion)
        .buy("item_boots")
        .buy("item_wind_lace")
        .buy("item_ring_of_regen");
    assert!(s.view(lion).has_item("item_tranquil_boots"));
    assert_eq!(before - s.player(lion).gold(), 900);

    // Disassemble within 10s grace window returns all 3 components (combine-locked).
    s.hero(lion).disassemble("item_tranquil_boots");
    assert!(!s.view(lion).has_item("item_tranquil_boots"));
    assert!(s.view(lion).has_item("item_boots"));
    assert!(s.view(lion).has_item("item_wind_lace"));
    assert!(s.view(lion).has_item("item_ring_of_regen"));

    // Unlock to re-combine, wait >10s -> disassembly refused (DisassembleRule::Window) & 50% sellback = 450g.
    s.hero(lion)
        .set_combine_lock("item_boots", false)
        .set_combine_lock("item_wind_lace", false)
        .set_combine_lock("item_ring_of_regen", false);
    assert!(s.view(lion).has_item("item_tranquil_boots"));
    s.advance(11.s());
    s.hero(lion)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let before_sell = s.player(lion).gold();
    s.hero(lion).sell("item_tranquil_boots");
    assert_eq!(s.player(lion).gold() - before_sell, 450);
}
