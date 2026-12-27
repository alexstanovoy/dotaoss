//! Non-VScript shop, Secret Shop, paid recipe cost, lock-combine, 10 s grace disassemble,
//! and sellback tests for Rod of Atos (`item_rod_of_atos` + `item_recipe_rod_of_atos`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, Secret Shop restriction,
//! `Order::LockCombine`, `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn rod_of_atos_shop_secret_component_recipe_cost_lock_disassemble_and_sellback() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(secret).set_gold(15_000);

    // Pre-horn (0 passive GPM): Vitality Booster (1000 secret) + Staff of Wizardry (1000)
    // + Recipe (250) = 2250 exact gold.
    let mut spent = 0i32;
    let g_vit = s.player(lion).gold();
    s.hero(lion).buy("item_vitality_booster");
    spent += g_vit - s.player(lion).gold();
    s.hero(lion).at(home);
    let g_staff = s.player(lion).gold();
    s.hero(lion).buy("item_staff_of_wizardry");
    spent += g_staff - s.player(lion).gold();
    s.hero(lion)
        .set_combine_lock("item_staff_of_wizardry", true);
    let g_rec = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_rod_of_atos");
    spent += g_rec - s.player(lion).gold();
    assert_eq!(spent, 2250);
    assert!(!s.view(lion).has_item("item_rod_of_atos"));

    // Unlocking auto-combines into Rod of Atos.
    s.hero(lion)
        .set_combine_lock("item_staff_of_wizardry", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_rod_of_atos"));

    // Start match clock; disassemble succeeds inside 10 s grace window.
    s.start_game();
    s.advance(2.s());
    s.hero(lion).disassemble("item_rod_of_atos");
    assert!(!s.view(lion).has_item("item_rod_of_atos"));
    for part in [
        "item_staff_of_wizardry",
        "item_vitality_booster",
        "item_recipe_rod_of_atos",
    ] {
        assert!(s.view(lion).has_item(part), "missing {part}");
        s.hero(lion).set_combine_lock(part, false);
    }
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_rod_of_atos"));

    // Past 10 s grace window, disassemble is refused and sellback is 50% (1125 gold).
    s.advance(11.s());
    let slot = s.view(lion).item_slot("item_rod_of_atos");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_rod_of_atos");
    assert!((1125..=1126).contains(&(s.player(lion).gold() - g_pre)));

    // Paid recipe alone costs 250 gold, 50% (125) after 10 s.
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_rod_of_atos");
    assert!((249..=250).contains(&(g0 - s.player(lion).gold())));
    s.advance(11.s());
    let g1 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_rod_of_atos");
    assert!((125..=126).contains(&(s.player(lion).gold() - g1)));
}
