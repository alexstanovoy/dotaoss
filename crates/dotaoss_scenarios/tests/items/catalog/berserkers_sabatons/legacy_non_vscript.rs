//! Non-VScript shop, paid recipe cost, lock-combine, 10 s grace disassemble, and sellback tests
//! for Berserker's Sabatons (`item_berserkers_sabatons` + `item_recipe_berserkers_sabatons`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, `Order::LockCombine`,
//! `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn berserkers_sabatons_shop_recipe_cost_lock_grace_disassemble_and_sellback() {
    let (mut s, [tide, _]) = TestServer::fountain_duel(HeroId::TIDEHUNTER, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(tide).at(home).set_gold(20_000);

    // Paid recipe alone costs 2000 gold, 100% refund within 10 s, 50% (1000) after 10 s.
    let g0 = s.player(tide).gold();
    s.hero(tide).buy("item_recipe_berserkers_sabatons");
    assert_eq!(g0 - s.player(tide).gold(), 2000);
    s.advance(2.s());
    let g1 = s.player(tide).gold();
    s.hero(tide).sell("item_recipe_berserkers_sabatons");
    assert_eq!(s.player(tide).gold() - g1, 2000);

    let g2 = s.player(tide).gold();
    s.hero(tide).buy("item_recipe_berserkers_sabatons");
    assert_eq!(g2 - s.player(tide).gold(), 2000);
    s.advance(11.s());
    let g3 = s.player(tide).gold();
    s.hero(tide).sell("item_recipe_berserkers_sabatons");
    assert_eq!(s.player(tide).gold() - g3, 1000);

    // Assemble: Phase Boots (1450) + Armlet (2500) + Recipe (2000) = 5950 gold.
    let mut spent = 0i32;
    for part in ["item_phase_boots", "item_armlet"] {
        let g = s.player(tide).gold();
        s.hero(tide).buy(part);
        spent += g - s.player(tide).gold();
    }
    s.hero(tide).set_combine_lock("item_armlet", true);
    let gr = s.player(tide).gold();
    s.hero(tide).buy("item_recipe_berserkers_sabatons");
    spent += gr - s.player(tide).gold();
    assert_eq!(spent, 5950);
    assert!(!s.view(tide).has_item("item_berserkers_sabatons"));

    // Unlocking auto-combines into Berserker's Sabatons.
    s.hero(tide).set_combine_lock("item_armlet", false);
    s.advance(100.ms());
    assert!(s.view(tide).has_item("item_berserkers_sabatons"));

    // Within 10 s grace window, disassemble splits back into Phase Boots + Armlet + Recipe.
    s.advance(2.s());
    s.hero(tide).disassemble("item_berserkers_sabatons");
    assert!(!s.view(tide).has_item("item_berserkers_sabatons"));
    for part in [
        "item_phase_boots",
        "item_armlet",
        "item_recipe_berserkers_sabatons",
    ] {
        assert!(s.view(tide).has_item(part), "missing {part}");
        s.hero(tide).set_combine_lock(part, false);
    }
    s.advance(100.ms());
    assert!(s.view(tide).has_item("item_berserkers_sabatons"));

    // After 10 s grace window, disassemble is refused and sellback is 50% (2975 gold).
    s.advance(11.s());
    let slot = s.view(tide).item_slot("item_berserkers_sabatons");
    s.hero(tide)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    let g_pre = s.player(tide).gold();
    s.hero(tide).sell("item_berserkers_sabatons");
    assert_eq!(s.player(tide).gold() - g_pre, 2975);
}
