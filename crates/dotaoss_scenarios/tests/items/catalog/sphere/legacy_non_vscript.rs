//! Non-VScript shop, Secret Shop, paid recipe cost, lock-combine, 10 s grace disassemble,
//! and sellback tests for Linken's Sphere (`item_sphere` + `item_recipe_sphere`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, Secret Shop restriction,
//! `Order::LockCombine`, `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn sphere_shop_secret_components_recipe_cost_lock_disassemble_and_sellback() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(secret).set_gold(15_000);

    // Pre-horn (0 passive GPM): Ultimate Orb (2800 secret) + Perseverance (Ring of Health 700 +
    // Void Stone 700, both secret = 1400) + Recipe (600) = 4800.
    let mut spent = 0i32;
    for part in ["item_ultimate_orb", "item_pers"] {
        let g = s.player(lion).gold();
        s.hero(lion).buy(part);
        spent += g - s.player(lion).gold();
    }
    s.hero(lion).at(home).set_combine_lock("item_pers", true);
    let g_rec = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_sphere");
    spent += g_rec - s.player(lion).gold();
    assert_eq!(spent, 4800);
    assert!(!s.view(lion).has_item("item_sphere"));

    // Unlocking auto-combines into Linken's Sphere.
    s.hero(lion).set_combine_lock("item_pers", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_sphere"));

    // Start match clock so 10 s grace timer runs; disassemble succeeds inside 10 s.
    s.start_game();
    s.advance(2.s());
    s.hero(lion).disassemble("item_sphere");
    assert!(!s.view(lion).has_item("item_sphere"));
    for part in ["item_pers", "item_ultimate_orb", "item_recipe_sphere"] {
        assert!(s.view(lion).has_item(part), "missing {part}");
        s.hero(lion).set_combine_lock(part, false);
    }
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_sphere"));

    // Past 10 s grace window, disassemble is refused and sellback is 50% (2400 gold).
    s.advance(11.s());
    let slot = s.view(lion).item_slot("item_sphere");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_sphere");
    assert!((2400..=2401).contains(&(s.player(lion).gold() - g_pre)));

    // Paid recipe alone costs 600 gold, 50% (300) after 10 s.
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_sphere");
    assert!((599..=600).contains(&(g0 - s.player(lion).gold())));
    s.advance(11.s());
    let g1 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_sphere");
    assert!((300..=301).contains(&(s.player(lion).gold() - g1)));
}
