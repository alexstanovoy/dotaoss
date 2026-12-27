//! Non-VScript shop, 0-cost recipe assembly, lock-combine, DisassembleRule::Always, refund,
//! sellback, and exact mana_regen view tests for Ristul's Devotion (`item_ristuls_devotion`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, `Order::LockCombine`,
//! `Order::Disassemble`, and direct `mana_regen` property reads.

use dotaoss_proto::{Fixed, HeroId, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, Interval, TestServer};

#[test]
fn ristuls_devotion_shop_cost_combine_lock_always_disassemble_and_exact_mana_regen() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(lion).at(home).set_gold(10_000);

    let mreg0 = s.view(lion).mana_regen;
    let g0 = s.player(lion).gold();

    // Components: Vladmir's (2200) + Splintmail (950) + Voodoo Mask (650) = 3800 total (0-cost recipe).
    s.hero(lion).buy("item_vladmir").buy("item_splintmail");
    s.hero(lion).set_combine_lock("item_splintmail", true);
    s.hero(lion).buy("item_voodoo_mask");
    assert_eq!(g0 - s.player(lion).gold(), 3800);
    assert!(!s.view(lion).has_item("item_ristuls_devotion"));

    // Unlocking combines into Ristul's Devotion (+1.0 carried + +1.0 aura = +2.0/s mana regen,
    // quantized independently per tick at 30 Hz -> 2 * floor(65536/30) * 30 = 131040 raw = 1.99951).
    // The aura of the Vladmir's that went into it runs out its half second first.
    s.hero(lion).set_combine_lock("item_splintmail", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_ristuls_devotion"));
    s.advance(600.ms());
    Interval::data(
        "two +1.0/s regen components floored at 30 Hz (131040..=131072 raw)",
        Fixed { raw: 131_040 }..=Fixed::from_int(2),
    )
    .assert_contains(s.view(lion).mana_regen - mreg0, "+2.0 mana/s regen");

    // DisassembleRule::Always: disassembles cleanly even AFTER 10 s grace window.
    s.advance(12.s());
    s.hero(lion).disassemble("item_ristuls_devotion");
    assert!(!s.view(lion).has_item("item_ristuls_devotion"));
    assert!(s.view(lion).has_item("item_vladmir"));
    assert!(s.view(lion).has_item("item_splintmail"));
    assert!(s.view(lion).has_item("item_voodoo_mask"));

    // Unlocking disassembled components re-combines; post-10 s sellback is 50% (1900 gold).
    s.hero(lion).set_combine_lock("item_vladmir", false);
    s.hero(lion).set_combine_lock("item_splintmail", false);
    s.hero(lion).set_combine_lock("item_voodoo_mask", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_ristuls_devotion"));
    let g_before_sell = s.player(lion).gold();
    s.hero(lion).sell("item_ristuls_devotion");
    assert_eq!(s.player(lion).gold() - g_before_sell, 1900);
}
