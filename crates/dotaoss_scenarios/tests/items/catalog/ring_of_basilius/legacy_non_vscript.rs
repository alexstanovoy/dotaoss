//! Non-VScript recipe, shop economy, lock-combine, and disassembly tests for
//! Ring of Basilius (`item_ring_of_basilius` + `item_recipe_ring_of_basilius`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn ring_of_basilius_recipe_cost_standalone_recipe_lock_disassemble_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::ANTIMAGE, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(10_000);

    // Standalone recipe costs 250g, is non-activatable, and refunds 100% within 10s.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_ring_of_basilius");
    assert_eq!(g0 - s.player(hero).gold(), 250);
    s.hero(hero)
        .try_use_item("item_recipe_ring_of_basilius")
        .expect_any_rejected();
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_ring_of_basilius");
    assert_eq!(s.player(hero).gold() - g1, 250);

    // Full build: Sage's Mask (175g) + Recipe (250g) = 425g; locking prevents combine until unlocked.
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_sobi_mask");
    s.hero(hero).set_combine_lock("item_sobi_mask", true);
    s.hero(hero).buy("item_recipe_ring_of_basilius");
    assert_eq!(g2 - s.player(hero).gold(), 425);
    assert!(!s.view(hero).has_item("item_ring_of_basilius"));

    s.hero(hero).set_combine_lock("item_sobi_mask", false);
    assert!(s.view(hero).has_item("item_ring_of_basilius"));

    // Within 10s grace window, disassembling returns both locked Sage's Mask and Recipe.
    s.hero(hero).disassemble("item_ring_of_basilius");
    assert!(!s.view(hero).has_item("item_ring_of_basilius"));
    assert!(s.view(hero).has_item("item_sobi_mask"));
    assert!(s.view(hero).has_item("item_recipe_ring_of_basilius"));

    s.hero(hero)
        .set_combine_lock("item_sobi_mask", false)
        .set_combine_lock("item_recipe_ring_of_basilius", false);
    assert!(s.view(hero).has_item("item_ring_of_basilius"));

    // After 10s grace window, disassembly is forbidden and sellback is floor(425 / 2) = 212g.
    s.advance(11.s());
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g3 = s.player(hero).gold();
    s.hero(hero).sell("item_ring_of_basilius");
    assert_eq!(s.player(hero).gold() - g3, 212);
}
