//! Non-VScript recipe, shop economy, lock-combine, and disassembly tests for
//! Mekansm (`item_mekansm` + `item_recipe_mekansm`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn mekansm_recipe_cost_standalone_recipe_lock_disassemble_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::AXE);
    s.start_game();
    s.hero(hero).set_gold(10_000);

    // Standalone recipe costs 850g, non-activatable, full refund within 10s.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_mekansm");
    assert_eq!(g0 - s.player(hero).gold(), 850);
    s.hero(hero)
        .try_use_item("item_recipe_mekansm")
        .expect_any_rejected();
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_mekansm");
    assert_eq!(s.player(hero).gold() - g1, 850);

    // Full build: Headdress (425) + Chainmail (500) + Recipe (850) = 1775g.
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_headdress").buy("item_chainmail");
    s.hero(hero).set_combine_lock("item_chainmail", true);
    s.hero(hero).buy("item_recipe_mekansm");
    assert_eq!(g2 - s.player(hero).gold(), 1775);
    assert!(!s.view(hero).has_item("item_mekansm"));

    s.hero(hero).set_combine_lock("item_chainmail", false);
    assert!(s.view(hero).has_item("item_mekansm"));

    // Grace disassemble within 10s returns locked components + recipe; forbidden after 10s.
    s.hero(hero).disassemble("item_mekansm");
    assert!(s.view(hero).has_item("item_headdress"));
    assert!(s.view(hero).has_item("item_chainmail"));
    assert!(s.view(hero).has_item("item_recipe_mekansm"));
    s.hero(hero)
        .set_combine_lock("item_headdress", false)
        .set_combine_lock("item_chainmail", false)
        .set_combine_lock("item_recipe_mekansm", false);
    assert!(s.view(hero).has_item("item_mekansm"));

    s.advance(11.s());
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g3 = s.player(hero).gold();
    s.hero(hero).sell("item_mekansm");
    assert_eq!(s.player(hero).gold() - g3, 887);
}
