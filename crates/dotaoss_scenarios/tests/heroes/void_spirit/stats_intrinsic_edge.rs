//! Void Spirit base stats, Universal + Intrinsic Edge innate scaling, Break, and fractional
//! growth precision scenarios (build 7029).

use dotaoss_proto::{Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::fx;

#[test]
fn void_spirit_base_stats_intrinsic_edge_break_and_l30_growth() {
    // Build 7029 Void Spirit (Universal + Intrinsic Edge: +30% secondary stat bonus, +15% dmg stat bonus):
    //   STR 22 + 2.6, AGI 22 + 2.2, INT 24 + 3.1, base armor -1, dmg 18..22 (avg 20), MS 290, range 200.
    //   L1:  640 HP, 363 mana, 2.66667 armor (-1 + 22/6 = 16/6), 55 avg dmg, 290 MS.
    //   Break disables Intrinsic Edge damage bonus (55 -> 50 at L1) while leaving armor unchanged!
    //   L30 (unspent attribute bonuses: STR 97.4->97, AGI 85.8, INT 113.9->113):
    //        2140 HP, 1431 mana, 13.30 armor (-1 + 85.8/6).
    let (mut s, [vs, _foe]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(800).held().no_auto_attack(),
    ])
    .build();

    let obs1 = s.observe(vs);
    obs1.max_hp.assert_eq(640);
    obs1.max_mana.assert_eq(363);
    obs1.armor
        .assert_ratio(16, 6, "L1 Void Spirit armor -1 + 22/6 = 2.66667");
    obs1.attack_damage.assert_eq(55);
    obs1.move_speed.assert_eq(fx(290));

    // Break suppresses Intrinsic Edge +15% damage bonus (55 -> 50) without changing armor!
    s.break_passives(vs, 2.s());
    s.observe(vs).broken.assert_true();
    s.observe(vs).attack_damage.assert_eq(50);
    s.observe(vs)
        .armor
        .assert_ratio(16, 6, "Break leaves Void Spirit armor unchanged at 2.66667");
    s.advance(2.2.s());
    s.observe(vs).attack_damage.assert_eq(55);

    s.hero(vs).level(30);
    let obs30 = s.observe(vs);
    obs30.max_hp.assert_eq(2140);
    obs30.max_mana.assert_eq(1431);
    obs30.armor.assert_in(Interval::data(
        "L30 Void Spirit armor -1 + 85.8/6 = 13.30",
        Fixed::from_ratio(1328, 100)..=Fixed::from_ratio(1332, 100),
    ));
}

#[test]
fn void_spirit_exact_fractional_growth_at_l6_l11_and_l21() {
    // Live Dota 7029 exact stats at L6, L11, L21 (unspent attribute bonuses):
    //   L6  (STR 35.0, AGI 33.0, INT 39.5->39): 900 HP, 543 mana, 4.50000 armor (27/6), 75 avg dmg.
    //   L11 (STR 48.0, AGI 44.0, INT 55.0):    1160 HP, 735 mana, 6.33333 armor (38/6), 95 avg dmg.
    //   L21 (STR 74.0, AGI 66.0, INT 86.0):    1680 HP, 1107 mana, 10.00000 armor (60/6).
    let (mut s, [vs, _foe]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(800).held().no_auto_attack(),
    ])
    .build();

    // Positive control at L1: exact in both engines.
    s.observe(vs).max_hp.assert_eq(640);
    s.observe(vs)
        .armor
        .assert_ratio(16, 6, "L1 Void Spirit armor 2.66667");

    s.hero(vs).level(6);
    s.observe(vs).max_hp.assert_eq(900);
    s.observe(vs).max_mana.assert_eq(543);
    s.observe(vs).armor.assert_in(Interval::data(
        "L6 armor -1 + 33/6 = 4.5: live float32 4.5000010 between Q16.16 294912 and 294913",
        Fixed::from_raw(294_912)..=Fixed::from_raw(294_913),
    ));

    s.hero(vs).level(11);
    s.observe(vs).max_hp.assert_eq(1160);
    s.observe(vs).max_mana.assert_eq(735);
    s.observe(vs)
        .armor
        .assert_ratio(38, 6, "L11 Void Spirit armor -1 + 44/6 = 6.33333");

    s.hero(vs).level(21);
    s.observe(vs).max_hp.assert_eq(1680);
    s.observe(vs).max_mana.assert_eq(1107);
    s.observe(vs).armor.assert_in(Interval::data(
        "L21 armor -1 + 66/6 = 10: live float32 10.0000029 between Q16.16 655360 and 655361",
        Fixed::from_raw(655_360)..=Fixed::from_raw(655_361),
    ));
}

/// Live 7029 (`w18_05`, `w18b_03`): Void Spirit's Manta illusions inherit Intrinsic Edge secondary
/// attribute scaling (`stats/mod.rs:3730` gates it on `!illusion`).
#[test]
#[ignore = "pv3 RED: R4-051 Void Spirit Manta illusion loses Intrinsic Edge attribute scaling (stats/mod.rs:3730)"]
fn void_spirit_manta_illusion_inherits_intrinsic_edge_bonuses() {
    use dotaoss_proto::ItemId;

    let (mut s, [vs, _foe]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT).level(18).item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    let real_dmg = s.view(vs).attack_damage;
    s.hero(vs).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(vs, 0);
    let ill_dmg = s.unit_view(ill).attack_damage;
    assert_eq!(
        ill_dmg, real_dmg,
        "Void Spirit Manta illusion must inherit Intrinsic Edge +15% damage scaling (real={real_dmg}, ill={ill_dmg})"
    );
}
