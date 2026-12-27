//! Non-VScript recipe, shop economy, lock-combine, and disassembly tests for
//! Guardian Greaves (`item_guardian_greaves` + `item_recipe_guardian_greaves`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn guardian_greaves_recipe_cost_standalone_recipe_lock_disassemble_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::AXE);
    s.start_game();
    s.hero(hero).set_gold(20_000);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_guardian_greaves");
    assert_eq!(g0 - s.player(hero).gold(), 1075);
    s.hero(hero)
        .try_use_item("item_recipe_guardian_greaves")
        .expect_any_rejected();
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_guardian_greaves");
    assert_eq!(s.player(hero).gold() - g1, 1075);

    // Full build: Arcane Boots (1500) + Mekansm (1775) + Recipe (1075) = 4350g.
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_arcane_boots").buy("item_mekansm");
    s.hero(hero).set_combine_lock("item_mekansm", true);
    s.hero(hero).buy("item_recipe_guardian_greaves");
    assert_eq!(g2 - s.player(hero).gold(), 4350);
    assert!(!s.view(hero).has_item("item_guardian_greaves"));

    s.hero(hero).set_combine_lock("item_mekansm", false);
    assert!(s.view(hero).has_item("item_guardian_greaves"));

    s.hero(hero).disassemble("item_guardian_greaves");
    assert!(s.view(hero).has_item("item_arcane_boots"));
    assert!(s.view(hero).has_item("item_mekansm"));
    assert!(s.view(hero).has_item("item_recipe_guardian_greaves"));
    s.hero(hero)
        .set_combine_lock("item_arcane_boots", false)
        .set_combine_lock("item_mekansm", false)
        .set_combine_lock("item_recipe_guardian_greaves", false);
    assert!(s.view(hero).has_item("item_guardian_greaves"));

    s.advance(11.s());
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g3 = s.player(hero).gold();
    s.hero(hero).sell("item_guardian_greaves");
    assert_eq!(s.player(hero).gold() - g3, 2175);
}
