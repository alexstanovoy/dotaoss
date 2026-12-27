//! Non-VScript shop, paid recipe cost, lock-combine, 10 s grace disassemble, and refund/sellback
//! tests for Drum of Endurance (`item_ancient_janggo` + `item_recipe_ancient_janggo`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, `Order::LockCombine`,
//! `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn ancient_janggo_shop_recipe_cost_lock_grace_disassemble_and_sellback() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(lion).at(home).set_gold(10_000);

    // Pre-horn (0 passive GPM): assemble Headdress (425) + Belt of Strength (450) + Wind Lace (225)
    // + Recipe (525) = 1625 exact gold; lock-combining holds assembly until unlocked.
    let mut spent = 0i32;
    for part in ["item_headdress", "item_belt_of_strength", "item_wind_lace"] {
        let g = s.player(lion).gold();
        s.hero(lion).buy(part);
        spent += g - s.player(lion).gold();
    }
    s.hero(lion).set_combine_lock("item_wind_lace", true);
    let gr = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_ancient_janggo");
    spent += gr - s.player(lion).gold();
    assert_eq!(spent, 1625);
    assert!(!s.view(lion).has_item("item_ancient_janggo"));

    // Unlocking auto-combines into Drum of Endurance.
    s.hero(lion).set_combine_lock("item_wind_lace", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_ancient_janggo"));

    // Start match clock so 10 s refund/disassemble grace timer runs.
    s.start_game();
    // Disassemble allowed inside 10 s grace window.
    s.advance(2.s());
    s.hero(lion).disassemble("item_ancient_janggo");
    assert!(!s.view(lion).has_item("item_ancient_janggo"));
    for part in [
        "item_headdress",
        "item_belt_of_strength",
        "item_wind_lace",
        "item_recipe_ancient_janggo",
    ] {
        assert!(s.view(lion).has_item(part), "missing {part}");
        s.hero(lion).set_combine_lock(part, false);
    }
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_ancient_janggo"));

    // Past 10 s grace window, disassemble is refused and sellback is 50% (812 gold).
    s.advance(11.s());
    let slot = s.view(lion).item_slot("item_ancient_janggo");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_ancient_janggo");
    assert!((812..=813).contains(&(s.player(lion).gold() - g_pre)));

    // Standalone paid recipe costs 525 gold, 100% refund within 10 s, 50% (262) after 10 s.
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_ancient_janggo");
    assert!((524..=525).contains(&(g0 - s.player(lion).gold())));
    s.advance(2.s());
    let g1 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_ancient_janggo");
    assert!((525..=526).contains(&(s.player(lion).gold() - g1)));

    s.hero(lion).buy("item_recipe_ancient_janggo");
    s.advance(11.s());
    let g2 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_ancient_janggo");
    assert!((262..=263).contains(&(s.player(lion).gold() - g2)));
}
