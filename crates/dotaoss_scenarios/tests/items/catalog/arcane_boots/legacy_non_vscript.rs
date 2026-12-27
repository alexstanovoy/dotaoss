//! Non-VScript shop, paid recipe cost, lock-combine, 10 s grace disassemble, and refund/sellback
//! tests for Arcane Boots (`item_arcane_boots` + `item_recipe_arcane_boots`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, `Order::LockCombine`,
//! `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn arcane_boots_shop_recipe_cost_lock_grace_disassemble_and_sellback() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(lion).at(home).set_gold(10_000);

    // Pre-horn (0 passive GPM): assemble Boots (500) + Ring of Basilius (425) + Wizard Hat (250)
    // + Recipe (325) = 1500 exact gold.
    let mut spent = 0i32;
    for part in ["item_boots", "item_ring_of_basilius", "item_wizard_hat"] {
        let g = s.player(lion).gold();
        s.hero(lion).buy(part);
        spent += g - s.player(lion).gold();
    }
    s.hero(lion).set_combine_lock("item_boots", true);
    let gr = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_arcane_boots");
    spent += gr - s.player(lion).gold();
    assert_eq!(spent, 1500);
    assert!(!s.view(lion).has_item("item_arcane_boots"));

    // Unlocking auto-combines into Arcane Boots.
    s.hero(lion).set_combine_lock("item_boots", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_arcane_boots"));

    // Start match clock so 10 s refund/disassemble grace timer runs.
    s.start_game();
    s.advance(2.s());
    s.hero(lion).disassemble("item_arcane_boots");
    assert!(!s.view(lion).has_item("item_arcane_boots"));
    for part in [
        "item_boots",
        "item_ring_of_basilius",
        "item_wizard_hat",
        "item_recipe_arcane_boots",
    ] {
        assert!(
            s.view(lion).has_item(part),
            "missing {part} after disassemble"
        );
        s.hero(lion).set_combine_lock(part, false);
    }
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_arcane_boots"));

    // Past 10 s grace window, disassemble is refused and sellback is 50% (750 gold).
    s.advance(11.s());
    let slot = s.view(lion).item_slot("item_arcane_boots");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_arcane_boots");
    assert!((750..=751).contains(&(s.player(lion).gold() - g_pre)));

    // Paid recipe alone costs 325 gold, 100% refund within 10 s, 50% (162) after 10 s.
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_arcane_boots");
    assert!((324..=325).contains(&(g0 - s.player(lion).gold())));
    s.advance(2.s());
    let g1 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_arcane_boots");
    assert!((325..=326).contains(&(s.player(lion).gold() - g1)));

    s.hero(lion).buy("item_recipe_arcane_boots");
    s.advance(11.s());
    let g2 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_arcane_boots");
    assert!((162..=163).contains(&(s.player(lion).gold() - g2)));
}
