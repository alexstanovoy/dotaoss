//! Non-VScript shop, paid recipe cost, lock-combine, 10 s grace disassemble, and sellback
//! tests for Manta Style (`item_manta` + `item_recipe_manta`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, `Order::LockCombine`,
//! `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn manta_shop_recipe_cost_lock_grace_disassemble_and_sellback() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(lion).at(home).set_gold(15_000);

    // Pre-horn (0 passive GPM): Yasha (2000) + Diadem (1000) + Recipe (1550) = 4550 exact gold.
    let mut spent = 0i32;
    for part in ["item_yasha", "item_diadem"] {
        let g = s.player(lion).gold();
        s.hero(lion).buy(part);
        spent += g - s.player(lion).gold();
    }
    s.hero(lion).set_combine_lock("item_yasha", true);
    let gr = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_manta");
    spent += gr - s.player(lion).gold();
    assert_eq!(spent, 4550);
    assert!(!s.view(lion).has_item("item_manta"));

    // Unlocking auto-combines into Manta Style.
    s.hero(lion).set_combine_lock("item_yasha", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_manta"));

    // Start match clock; disassemble succeeds inside 10 s grace window.
    s.start_game();
    s.advance(2.s());
    s.hero(lion).disassemble("item_manta");
    assert!(!s.view(lion).has_item("item_manta"));
    for part in ["item_yasha", "item_diadem", "item_recipe_manta"] {
        assert!(s.view(lion).has_item(part), "missing {part}");
        s.hero(lion).set_combine_lock(part, false);
    }
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_manta"));

    // Past 10 s grace window, disassemble is refused and sellback is 50% (2275 gold).
    s.advance(11.s());
    let slot = s.view(lion).item_slot("item_manta");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_manta");
    assert!((2275..=2276).contains(&(s.player(lion).gold() - g_pre)));

    // Paid recipe alone costs 1550 gold, 50% (775) after 10 s.
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_manta");
    assert!((1549..=1550).contains(&(g0 - s.player(lion).gold())));
    s.advance(11.s());
    let g1 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_manta");
    assert!((775..=776).contains(&(s.player(lion).gold() - g1)));
}
