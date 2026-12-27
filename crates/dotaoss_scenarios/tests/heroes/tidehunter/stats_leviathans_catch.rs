//! Tidehunter base stats, fractional growth precision, and Leviathan's Catch innate scenarios (build 7029).

use dotaoss_proto::{Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::fx;

#[test]
fn tidehunter_base_stats_even_level_leviathans_catch_and_l30_growth() {
    // Build 7029 Tidehunter (STR primary):
    //   STR 25 + 3.7, AGI 15 + 1.5, INT 20 + 1.7, base armor 0, dmg 25..31 (avg 28+STR), MS 300.
    //   Leviathan's Catch innate: +5 max HP, +2 attack range, +1 damage block on every even level!
    //   L1 (0 catch): 700 HP, 315 mana, 2.5 armor (15/6), 53 avg dmg, 300 MS.
    //   L2 (1 catch, STR 28.7->28, INT 21.7->21): 765 HP (200+560+5), 327 mana, 56 avg dmg.
    //   L4 (2 catch, STR 36.1->36, INT 25.1->25): 930 HP (200+720+10), 375 mana, 64 avg dmg.
    //   L6 (3 catch, STR 43.5->43, INT 28.5->28): 1075 HP (200+860+15), 411 mana, 71 avg dmg.
    //   L30 (15 catch, unspent attrs: STR 132.3->132, AGI 58.5, INT 69.3->69):
    //       2915 HP (200+2640+75), 903 mana, 9.75 armor (58.5/6), 160 avg dmg.
    let (mut s, [tide, _foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(800).held().no_auto_attack(),
    ])
    .build();

    let obs1 = s.observe(tide);
    obs1.max_hp.assert_eq(700);
    obs1.max_mana.assert_eq(315);
    obs1.armor
        .assert_ratio(15, 6, "L1 Tidehunter armor 15/6 = 2.5");
    obs1.attack_damage.assert_eq(53);
    obs1.move_speed.assert_eq(fx(300));

    s.hero(tide).level(2);
    s.advance(100.ms());
    s.observe(tide).max_hp.assert_eq(765);
    s.observe(tide).max_mana.assert_eq(327);
    s.observe(tide).attack_damage.assert_eq(56);

    s.hero(tide).level(4);
    s.advance(100.ms());
    s.observe(tide).max_hp.assert_eq(930);
    s.observe(tide).max_mana.assert_eq(375);
    s.observe(tide).attack_damage.assert_eq(64);

    s.hero(tide).level(6);
    s.advance(100.ms());
    s.observe(tide).max_hp.assert_eq(1075);
    s.observe(tide).max_mana.assert_eq(411);
    s.observe(tide).attack_damage.assert_eq(71);

    s.hero(tide).level(30);
    s.advance(100.ms());
    let obs30 = s.observe(tide);
    obs30.max_hp.assert_eq(2915);
    obs30.max_mana.assert_eq(903);
    obs30.attack_damage.assert_eq(160);
    obs30.armor.assert_in(Interval::data(
        "L30 Tidehunter armor 58.5/6 = 9.75",
        Fixed::from_ratio(973, 100)..=Fixed::from_ratio(977, 100),
    ));
}

#[test]
fn tidehunter_exact_fractional_growth_at_l11_and_l21() {
    // Live Dota 7029 exact stats at L11 & L21 (unspent attribute bonuses):
    //   L11 (5 catches, STR 62.0, AGI 30.0, INT 37.0): 1465 HP, 519 mana, 5.0 armor, 90 avg dmg.
    //   L21 (10 catches, STR 99.0, AGI 45.0, INT 54.0): 2230 HP, 723 mana, 7.5 armor.
    // Whole-point `assert_eq` lowers to +-1 on live, so the L11 damage check, where live's float32
    // STR of 62.0000076 agrees, uses an exact single-value interval.
    let (mut s, [tide, _foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(800).held().no_auto_attack(),
    ])
    .build();

    // Positive control at L6 (STR 43.5->43, INT 28.5->28): exact in both engines.
    s.hero(tide).level(6);
    s.advance(100.ms());
    s.observe(tide).max_hp.assert_eq(1075);
    s.observe(tide).max_mana.assert_eq(411);
    s.observe(tide).attack_damage.assert_eq(71);

    s.hero(tide).level(11);
    s.advance(100.ms());
    s.observe(tide).max_hp.assert_eq(1465);
    s.observe(tide).max_mana.assert_eq(519);
    s.observe(tide).attack_damage.assert_in(Interval::data(
        "L11 avg base 28 + floor(live float32 STR 62.0000076) = 90",
        90..=90,
    ));

    s.hero(tide).level(21);
    s.advance(100.ms());
    s.observe(tide).max_hp.assert_eq(2230);
    s.observe(tide).max_mana.assert_eq(723);
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 98.9999771 and loses the
    // point (live 126). The exact decimal is whole: 127.
    s.observe(tide).attack_damage.assert_eq(127);
}

/// Parity contract (code audit): Tidehunter's Manta illusions inherit Leviathan's Catch bonus max HP and attack range
/// (`stats/fold.rs:573` gates `TIDEHUNTER_LEVIATHANS_CATCH` on `!wearer.illusion`).
#[test]
#[ignore = "pv3 RED: R4-053 Tidehunter Manta illusion loses Leviathan's Catch bonus HP and range (stats/fold.rs:573)"]
fn tidehunter_manta_illusion_inherits_leviathans_catch_hp_and_range() {
    use dotaoss_proto::ItemId;

    let (mut s, [tide, _foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).level(30).item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    let real_hp = s.view(tide).max_hp;
    let real_range = s.view(tide).as_view().attack_range;
    s.hero(tide).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(tide, 0);
    assert_eq!(
        s.unit_view(ill).max_hp,
        real_hp,
        "L30 Tidehunter Manta illusion must inherit Leviathan's Catch +75 max HP (real={real_hp}, ill={})",
        s.unit_view(ill).max_hp
    );
    assert_eq!(
        s.unit_view(ill).as_view().attack_range,
        real_range,
        "L30 Tidehunter Manta illusion must inherit Leviathan's Catch bonus attack range (real={real_range}, ill={})",
        s.unit_view(ill).as_view().attack_range
    );
}
