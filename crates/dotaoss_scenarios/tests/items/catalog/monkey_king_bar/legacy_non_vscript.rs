//! Non-VScript recipe, shop economy, lock-combine, and disassembly tests for
//! Monkey King Bar (`item_monkey_king_bar` + `item_recipe_monkey_king_bar`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn monkey_king_bar_recipe_cost_standalone_recipe_lock_disassemble_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(20_000);

    // 1. Standalone paid recipe: 900g, non-activatable, 10s full refund.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_monkey_king_bar");
    assert_eq!(g0 - s.player(hero).gold(), 900);
    s.hero(hero)
        .try_use_item("item_recipe_monkey_king_bar")
        .expect_any_rejected();
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_monkey_king_bar");
    assert_eq!(s.player(hero).gold() - g1, 900);

    // 2. Full build: Demon Edge (2200) + Blitz Knuckles (1000) + Quarterstaff (900) + Recipe (900) = 5000g.
    //    Demon Edge is Secret Shop -> grant Demon Edge or test at Secret Shop!
    let secret = s.secret_shop_pos(dotaoss_proto::Team::Radiant);
    let g2 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_blitz_knuckles")
        .buy("item_quarterstaff");
    s.hero(hero).set_combine_lock("item_quarterstaff", true);
    s.hero(hero).buy("item_recipe_monkey_king_bar");
    s.hero(hero).at(secret).buy("item_demon_edge");
    assert_eq!(g2 - s.player(hero).gold(), 5000);
    assert!(!s.view(hero).has_item("item_monkey_king_bar"));

    s.hero(hero).set_combine_lock("item_quarterstaff", false);
    assert!(s.view(hero).has_item("item_monkey_king_bar"));

    // 3. Disassemble within 10s grace window returns components + recipe.
    s.hero(hero).disassemble("item_monkey_king_bar");
    assert!(s.view(hero).has_item("item_demon_edge"));
    assert!(s.view(hero).has_item("item_blitz_knuckles"));
    assert!(s.view(hero).has_item("item_quarterstaff"));
    assert!(s.view(hero).has_item("item_recipe_monkey_king_bar"));
    s.hero(hero)
        .set_combine_lock("item_demon_edge", false)
        .set_combine_lock("item_blitz_knuckles", false)
        .set_combine_lock("item_quarterstaff", false)
        .set_combine_lock("item_recipe_monkey_king_bar", false);
    assert!(s.view(hero).has_item("item_monkey_king_bar"));

    // 4. After 10s grace window: not disassemblable, 50% sellback (2500g).
    s.advance(11.s());
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g3 = s.player(hero).gold();
    s.hero(hero).sell("item_monkey_king_bar");
    assert_eq!(s.player(hero).gold() - g3, 2500);
}
