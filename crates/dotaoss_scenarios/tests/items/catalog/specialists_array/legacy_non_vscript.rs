//! Non-VScript recipe, shop economy, lock-combine, and disassembly tests for
//! Specialist's Array (`item_specialists_array` + `item_recipe_specialists_array`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn specialists_array_recipe_cost_standalone_recipe_lock_disassemble_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(15_000);

    // 1. Standalone paid recipe: 550g, non-activatable, 10s full refund.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_specialists_array");
    assert_eq!(g0 - s.player(hero).gold(), 550);
    s.hero(hero)
        .try_use_item("item_recipe_specialists_array")
        .expect_any_rejected();
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_specialists_array");
    assert_eq!(s.player(hero).gold() - g1, 550);

    // 2. Full build: Blade of Alacrity (1000) + Broadsword (1000) + Recipe (550) = 2550g.
    let g2 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_blade_of_alacrity")
        .buy("item_broadsword");
    s.hero(hero).set_combine_lock("item_broadsword", true);
    s.hero(hero).buy("item_recipe_specialists_array");
    assert_eq!(g2 - s.player(hero).gold(), 2550);
    assert!(!s.view(hero).has_item("item_specialists_array"));

    s.hero(hero).set_combine_lock("item_broadsword", false);
    assert!(s.view(hero).has_item("item_specialists_array"));

    // 3. Disassemble within 10s grace window returns components + recipe.
    s.hero(hero).disassemble("item_specialists_array");
    assert!(s.view(hero).has_item("item_blade_of_alacrity"));
    assert!(s.view(hero).has_item("item_broadsword"));
    assert!(s.view(hero).has_item("item_recipe_specialists_array"));
    s.hero(hero)
        .set_combine_lock("item_blade_of_alacrity", false)
        .set_combine_lock("item_broadsword", false)
        .set_combine_lock("item_recipe_specialists_array", false);
    assert!(s.view(hero).has_item("item_specialists_array"));

    // 4. After 10s grace window: not disassemblable, 50% sellback (1275g).
    s.advance(11.s());
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g3 = s.player(hero).gold();
    s.hero(hero).sell("item_specialists_array");
    assert_eq!(s.player(hero).gold() - g3, 1275);
}
