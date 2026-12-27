//! Non-VScript shop, paid recipe cost, lock-combine, 10 s grace disassemble, and sellback
//! tests for Crimson Guard (`item_crimson_guard` + `item_recipe_crimson_guard`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, `Order::LockCombine`,
//! `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn crimson_guard_shop_recipe_cost_lock_grace_disassemble_and_sellback() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(secret).set_gold(15_000);

    // Pre-horn (0 passive GPM): Vanguard (Ring of Health 700 + Vitality Booster 1000 secret = 1700)
    // + Buckler (425) + Helm of Iron Will (975) + Recipe (625) = 3725 exact gold.
    let mut spent = 0i32;
    let gv = s.player(lion).gold();
    s.hero(lion).buy("item_vanguard");
    spent += gv - s.player(lion).gold();
    s.hero(lion).at(home);
    for part in ["item_buckler", "item_helm_of_iron_will"] {
        let g = s.player(lion).gold();
        s.hero(lion).buy(part);
        spent += g - s.player(lion).gold();
    }
    s.hero(lion).set_combine_lock("item_buckler", true);
    let gr = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_crimson_guard");
    spent += gr - s.player(lion).gold();
    assert_eq!(spent, 3725);
    assert!(!s.view(lion).has_item("item_crimson_guard"));

    // Unlocking auto-combines into Crimson Guard.
    s.hero(lion).set_combine_lock("item_buckler", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_crimson_guard"));

    // Start match clock so 10 s grace timer runs; disassemble succeeds inside 10 s.
    s.start_game();
    s.advance(2.s());
    s.hero(lion).disassemble("item_crimson_guard");
    assert!(!s.view(lion).has_item("item_crimson_guard"));
    for part in [
        "item_vanguard",
        "item_buckler",
        "item_helm_of_iron_will",
        "item_recipe_crimson_guard",
    ] {
        assert!(s.view(lion).has_item(part), "missing {part}");
        s.hero(lion).set_combine_lock(part, false);
    }
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_crimson_guard"));

    // Past 10 s grace window, disassemble is refused and sellback is 50% (1862 gold).
    s.advance(11.s());
    let slot = s.view(lion).item_slot("item_crimson_guard");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_crimson_guard");
    assert!((1862..=1863).contains(&(s.player(lion).gold() - g_pre)));

    // Paid recipe alone costs 625 gold, 50% (312) after 10 s.
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_crimson_guard");
    assert!((624..=625).contains(&(g0 - s.player(lion).gold())));
    s.advance(11.s());
    let g1 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_crimson_guard");
    assert!((312..=313).contains(&(s.player(lion).gold() - g1)));
}
