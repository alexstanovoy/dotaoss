//! Non-VScript implicit recipe, shop economy, lock-combine, and disassembly tests for
//! Nullifier (`item_nullifier`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn nullifier_implicit_recipe_secret_shop_lock_disassemble_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(20_000);

    // 1. Implicit 0g recipe: Splintmail (950, Home Shop) + Sacred Relic (3400, Secret Shop) = 4350g.
    let secret = s.secret_shop_pos(Team::Radiant);
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_splintmail");
    s.hero(hero).set_combine_lock("item_splintmail", true);
    s.hero(hero).at(secret).buy("item_relic");
    assert_eq!(g0 - s.player(hero).gold(), 4350);
    assert!(!s.view(hero).has_item("item_nullifier"));

    s.hero(hero).set_combine_lock("item_splintmail", false);
    assert!(s.view(hero).has_item("item_nullifier"));

    // 2. Disassemble within 10s grace window returns components.
    s.hero(hero).disassemble("item_nullifier");
    assert!(s.view(hero).has_item("item_relic"));
    assert!(s.view(hero).has_item("item_splintmail"));
    s.hero(hero)
        .set_combine_lock("item_relic", false)
        .set_combine_lock("item_splintmail", false);
    assert!(s.view(hero).has_item("item_nullifier"));

    // 3. After 10s grace window: not disassemblable, 50% sellback (2175g).
    s.advance(11.s());
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_nullifier");
    assert_eq!(s.player(hero).gold() - g1, 2175);
}
