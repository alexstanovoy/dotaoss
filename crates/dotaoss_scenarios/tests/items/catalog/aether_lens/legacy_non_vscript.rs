//! Non-VScript shop economy & disassembly tests for Aether Lens
//! (`item_aether_lens` + `item_recipe_aether_lens`).
//!
//! `dotaoss_testkit` gap: `Order::Buy`, gold/sellback accounting, and `Order::Disassemble` are
//! not replayable in VScript oracle.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn aether_lens_shop_recipe_cost_sellback_and_disassemble_window() {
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

    // Exact sum: Energy Booster (800, Secret Shop) + Void Stone (700, Secret Shop) + Recipe (600) = 2100.
    let before = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_aether_lens");
    assert_eq!(before - s.player(lion).gold(), 600);

    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(secret);
    let before_ss = s.player(lion).gold();
    s.hero(lion)
        .buy("item_energy_booster")
        .buy("item_void_stone");
    assert_eq!(before_ss - s.player(lion).gold(), 1500);
    assert!(s.view(lion).has_item("item_aether_lens"));

    // Within 10s grace window: disassembles into all 3 parts (combine-locked).
    s.hero(lion).disassemble("item_aether_lens");
    assert!(!s.view(lion).has_item("item_aether_lens"));
    assert!(s.view(lion).has_item("item_energy_booster"));
    assert!(s.view(lion).has_item("item_void_stone"));
    assert!(s.view(lion).has_item("item_recipe_aether_lens"));

    // Re-combine, wait >10s -> disassembly refused & 50% sellback = 1050g.
    s.hero(lion)
        .set_combine_lock("item_energy_booster", false)
        .set_combine_lock("item_void_stone", false)
        .set_combine_lock("item_recipe_aether_lens", false);
    assert!(s.view(lion).has_item("item_aether_lens"));
    s.advance(11.s());
    s.hero(lion)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    s.hero(lion).at(fpos);
    let before_sell = s.player(lion).gold();
    s.hero(lion).sell("item_aether_lens");
    assert_eq!(s.player(lion).gold() - before_sell, 1050);
}
