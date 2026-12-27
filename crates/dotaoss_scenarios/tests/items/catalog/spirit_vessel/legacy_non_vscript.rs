//! Non-VScript shop, paid recipe cost, lock-combine, 10 s grace disassemble, and sellback
//! tests for Spirit Vessel (`item_spirit_vessel` + `item_recipe_spirit_vessel`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, `Order::LockCombine`,
//! `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn spirit_vessel_shop_recipe_cost_lock_grace_disassemble_and_sellback() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(lion).at(home).set_gold(15_000);

    // Pre-horn (0 passive GPM): Urn of Shadows (875) + Diadem (1000) + Recipe (850) = 2725 exact gold.
    let mut spent = 0i32;
    for part in ["item_urn_of_shadows", "item_diadem"] {
        let g = s.player(lion).gold();
        s.hero(lion).buy(part);
        spent += g - s.player(lion).gold();
    }
    s.hero(lion).set_combine_lock("item_diadem", true);
    let gr = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_spirit_vessel");
    spent += gr - s.player(lion).gold();
    assert_eq!(spent, 2725);
    assert!(!s.view(lion).has_item("item_spirit_vessel"));

    // Unlocking auto-combines into Spirit Vessel.
    s.hero(lion).set_combine_lock("item_diadem", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_spirit_vessel"));

    // Start match clock so 10 s grace timer runs; disassemble succeeds inside 10 s.
    s.start_game();
    s.advance(2.s());
    s.hero(lion).disassemble("item_spirit_vessel");
    assert!(!s.view(lion).has_item("item_spirit_vessel"));
    for part in [
        "item_urn_of_shadows",
        "item_diadem",
        "item_recipe_spirit_vessel",
    ] {
        assert!(s.view(lion).has_item(part), "missing {part}");
        s.hero(lion).set_combine_lock(part, false);
    }
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_spirit_vessel"));

    // Past 10 s grace window, disassemble is refused and sellback is 50% (1362 gold).
    s.advance(11.s());
    let slot = s.view(lion).item_slot("item_spirit_vessel");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_spirit_vessel");
    assert!((1362..=1363).contains(&(s.player(lion).gold() - g_pre)));

    // Paid recipe alone costs 850 gold, 50% (425) after 10 s.
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_spirit_vessel");
    assert!((849..=850).contains(&(g0 - s.player(lion).gold())));
    s.advance(11.s());
    let g1 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_spirit_vessel");
    assert!((425..=426).contains(&(s.player(lion).gold() - g1)));
}
