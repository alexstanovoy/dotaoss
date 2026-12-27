//! Non-VScript recipe, shop economy, lock-combine, and disassembly tests for
//! Overwhelming Blink (`item_overwhelming_blink` + `item_recipe_overwhelming_blink`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn overwhelming_blink_recipe_cost_standalone_recipe_secret_shop_lock_disassemble_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::PUDGE, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(25_000);

    // 1. Standalone paid recipe: 1750g, non-activatable, 10s full refund.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_overwhelming_blink");
    assert_eq!(g0 - s.player(hero).gold(), 1750);
    s.hero(hero)
        .try_use_item("item_recipe_overwhelming_blink")
        .expect_any_rejected();
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_overwhelming_blink");
    assert_eq!(s.player(hero).gold() - g1, 1750);

    // 2. Full build: Blink Dagger (2250) + Reaver (2800, Secret Shop) + Recipe (1750) = 6800g.
    let secret = s.secret_shop_pos(Team::Radiant);
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_blink");
    s.hero(hero).set_combine_lock("item_blink", true);
    s.hero(hero).buy("item_recipe_overwhelming_blink");
    s.hero(hero).at(secret).buy("item_reaver");
    assert_eq!(g2 - s.player(hero).gold(), 6800);
    assert!(!s.view(hero).has_item("item_overwhelming_blink"));

    s.hero(hero).set_combine_lock("item_blink", false);
    assert!(s.view(hero).has_item("item_overwhelming_blink"));

    // 3. Disassemble within 10s grace window returns Blink + Reaver + Recipe.
    s.hero(hero).disassemble("item_overwhelming_blink");
    assert!(s.view(hero).has_item("item_blink"));
    assert!(s.view(hero).has_item("item_reaver"));
    assert!(s.view(hero).has_item("item_recipe_overwhelming_blink"));
    s.hero(hero)
        .set_combine_lock("item_blink", false)
        .set_combine_lock("item_reaver", false)
        .set_combine_lock("item_recipe_overwhelming_blink", false);
    assert!(s.view(hero).has_item("item_overwhelming_blink"));

    // 4. After 10s grace window: not disassemblable, 50% sellback (3400g).
    s.advance(11.s());
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g3 = s.player(hero).gold();
    s.hero(hero).sell("item_overwhelming_blink");
    assert_eq!(s.player(hero).gold() - g3, 3400);
}
