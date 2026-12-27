//! Non-VScript shop, Secret Shop, paid recipe cost, lock-combine, 10 s grace disassemble,
//! and sellback tests for Heart of Tarrasque (`item_heart` + `item_recipe_heart`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, Secret Shop restriction,
//! `Order::LockCombine`, `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn heart_shop_secret_components_recipe_cost_lock_disassemble_and_sellback() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(secret).set_gold(15_000);

    // Pre-horn (0 passive GPM): Reaver (2800 secret) + Ring of Tarrasque (1700 secret)
    // + Recipe (800) = 5300 exact gold.
    let mut spent = 0i32;
    for part in ["item_reaver", "item_ring_of_tarrasque"] {
        let g = s.player(lion).gold();
        s.hero(lion).buy(part);
        spent += g - s.player(lion).gold();
    }
    s.hero(lion).at(home).set_combine_lock("item_reaver", true);
    let gr = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_heart");
    spent += gr - s.player(lion).gold();
    assert_eq!(spent, 5300);
    assert!(!s.view(lion).has_item("item_heart"));

    // Unlocking auto-combines into Heart of Tarrasque.
    s.hero(lion).set_combine_lock("item_reaver", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_heart"));

    // Start match clock so 10 s grace timer runs; disassemble succeeds inside 10 s.
    s.start_game();
    s.advance(2.s());
    s.hero(lion).disassemble("item_heart");
    assert!(!s.view(lion).has_item("item_heart"));
    for part in ["item_reaver", "item_ring_of_tarrasque", "item_recipe_heart"] {
        assert!(s.view(lion).has_item(part), "missing {part}");
        s.hero(lion).set_combine_lock(part, false);
    }
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_heart"));

    // Past 10 s grace window, disassemble is refused and sellback is 50% (2650 gold).
    s.advance(11.s());
    let slot = s.view(lion).item_slot("item_heart");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_heart");
    assert!((2650..=2651).contains(&(s.player(lion).gold() - g_pre)));

    // Paid recipe alone costs 800 gold, 50% (400) after 10 s.
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_heart");
    assert!((799..=800).contains(&(g0 - s.player(lion).gold())));
    s.advance(11.s());
    let g1 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_heart");
    assert!((400..=401).contains(&(s.player(lion).gold() - g1)));
}
