//! Non-VScript recipe, shop economy, charge-inheritance, lock-combine, and disassembly tests for
//! Holy Locket (`item_holy_locket` + `item_recipe_holy_locket`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn holy_locket_recipe_cost_standalone_recipe_lock_disassemble_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::OMNIKNIGHT, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(15_000);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_holy_locket");
    assert_eq!(g0 - s.player(hero).gold(), 1340);
    s.hero(hero)
        .try_use_item("item_recipe_holy_locket")
        .expect_any_rejected();
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_holy_locket");
    assert_eq!(s.player(hero).gold() - g1, 1340);

    // Full build: Magic Wand (460) + Crown (450) + Recipe (1340) = 2250g.
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_magic_wand").buy("item_crown");
    s.hero(hero).set_combine_lock("item_crown", true);
    s.hero(hero).buy("item_recipe_holy_locket");
    assert_eq!(g2 - s.player(hero).gold(), 2250);
    assert!(!s.view(hero).has_item("item_holy_locket"));

    s.hero(hero).set_combine_lock("item_crown", false);
    assert!(s.view(hero).has_item("item_holy_locket"));

    s.hero(hero).disassemble("item_holy_locket");
    assert!(s.view(hero).has_item("item_magic_wand"));
    assert!(s.view(hero).has_item("item_crown"));
    assert!(s.view(hero).has_item("item_recipe_holy_locket"));
    s.hero(hero)
        .set_combine_lock("item_magic_wand", false)
        .set_combine_lock("item_crown", false)
        .set_combine_lock("item_recipe_holy_locket", false);
    assert!(s.view(hero).has_item("item_holy_locket"));

    s.advance(11.s());
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g3 = s.player(hero).gold();
    s.hero(hero).sell("item_holy_locket");
    assert_eq!(s.player(hero).gold() - g3, 1125);
}
