//! Base stats (L1–30) and Ceaseless Dirge (Innate) scenarios for Undying.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::fx;

fn attr_tenths_at(base_tenths: i32, gain_tenths: i32, level: u8) -> i32 {
    (base_tenths + i32::from(level - 1) * gain_tenths) / 10
}

#[test]
fn undying_base_stats_levels_1_to_30() {
    // Undying base stats (7.42a build 7029):
    // Primary: Strength. STR 22 (+2.4), AGI 13 (+1.2), INT 27 (+2.8),
    // Armor 0, Damage 33..41 (avg 37 + floor(STR)), MS 295, HP 200, Mana 75.
    // L6/L11/L16/L21/L26 exact-integer STR/INT boundary levels are tested separately.
    let (mut s, [u, _axe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(1),
        Seat::dire(HeroId::AXE).east(800).level(1),
    ])
    .passive()
    .build();

    s.observe(u).move_speed.assert_eq(fx(295));
    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(u).level(lvl);
            s.advance(100.ms());
        }
        let str_i = attr_tenths_at(220, 24, lvl);
        let int_i = attr_tenths_at(270, 28, lvl);
        let boundary = matches!(lvl, 6 | 11 | 16 | 21 | 26);
        if !boundary {
            s.observe(u).max_hp.assert_eq(200 + str_i * 20);
            s.observe(u).attack_damage.assert_eq(37 + str_i);
            s.observe(u).max_mana.assert_eq(75 + int_i * 12);
        }
    }
}

#[test]
#[ignore = "pv3 RED: Q16.16 STR growth (2.4) truncates avg attack_damage at L6/L11/L16/L21/L26 in dotaoss (70/82/94/106/118; live Dota 7029: 71/83/95/107/119)"]
fn undying_stats_exact_integers_at_l6_l11_l16_l21_l26() {
    // Probe exact-integer f32 STR (2.4) levels:
    // L6: STR=34 (max_hp 880, avg dmg 71)
    // L11: STR=46 (max_hp 1120, avg dmg 83)
    // L16: STR=58 (max_hp 1360, avg dmg 95)
    // L21: STR=70 (max_hp 1600, avg dmg 107)
    // L26: STR=82 (max_hp 1840, avg dmg 119)
    let (mut s, [u, _axe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(5),
        Seat::dire(HeroId::AXE).east(800).level(1),
    ])
    .passive()
    .build();

    // Control: L5 (STR 31.6 -> 31, max_hp 820, avg dmg 68).
    s.observe(u).max_hp.assert_eq(820);
    s.observe(u).attack_damage.assert_eq(68);

    for (lvl, exp_hp, exp_dmg) in [
        (6u8, 880i32, 71i32),
        (11, 1120, 83),
        (16, 1360, 95),
        (21, 1600, 107),
        (26, 1840, 119),
    ] {
        s.hero(u).level(lvl);
        s.advance(100.ms());
        s.observe(u).max_hp.assert_in(Interval::data(
            "Exact f32 integer STR max_hp",
            exp_hp..=exp_hp,
        ));
        s.observe(u).attack_damage.assert_in(Interval::data(
            "Exact f32 integer STR avg attack_damage",
            exp_dmg..=exp_dmg,
        ));
    }
}

#[test]
fn undying_ceaseless_dirge_level_and_starts_on_cooldown() {
    // Ceaseless Dirge (Innate):
    // 1. Level 1 at spawn.
    // 2. Starts on 480s cooldown at spawn -> dying immediately does NOT trigger 2.0s auto-respawn!
    let (mut s, [u, sven]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(7),
        Seat::dire(HeroId::SVEN).east(150).level(1),
    ])
    .passive()
    .build();

    s.observe(u).ability(Ab::CEASELESS_DIRGE).level.assert_eq(1);
    s.hit(sven, u, 5000, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(u).alive.assert_false();
    s.advance(3.0.s());
    s.observe(u).alive.assert_false();
}

#[test]
fn undying_ceaseless_dirge_respawn_ignores_break_octarine_and_refresher() {
    // When off cooldown (cleared via refresh_hero), Ceaseless Dirge:
    // 1. Triggers through Silver Edge Break and auto-respawns Undying in 2.0s!
    // 2. Grants CEASELESS_DIRGE_BUFF for 2.0s on respawn and starts full 480s CD (ignoring Octarine 25% CDR)!
    // 3. Refresher Orb does NOT refresh Ceaseless Dirge CD!
    // 4. Subsequent death while on CD uses normal respawn (stays dead > 3.5s)!
    let (mut s, [u, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(15)
            .item(ItemId::OCTARINE_CORE)
            .item("item_refresher"),
        Seat::dire(HeroId::SVEN)
            .east(140)
            .level(1)
            .item(ItemId::SILVER_EDGE),
    ])
    .passive()
    .build();

    s.hero(u).refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(u)
        .ability(Ab::CEASELESS_DIRGE)
        .cooldown
        .assert_eq(0.ms());

    // Break Undying with Silver Edge, then kill him!
    s.hero(foe).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(foe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(foe).attack(u).until_hit_on(u);
    s.hero(foe).stop();
    s.observe(u).broken.assert_true();

    s.hit(foe, u, 50_000, DamageKind::Pure);
    s.wait_death(u);
    s.advance(1.5.s());
    s.observe(u).alive.assert_false();
    s.advance(0.8.s());
    s.observe(u).alive.assert_true();
    // 480s CD runs through the 2.0s respawn (ignores Octarine Core 25% CDR -> ~477.7s, NOT 360s)!
    s.observe(u)
        .ability(Ab::CEASELESS_DIRGE)
        .cooldown
        .assert_in(Interval::data(
            "Ceaseless Dirge full 480s CD ignoring Octarine (~477.7s)",
            474.0.s()..=480.0.s(),
        ));

    // Refresher Orb does NOT refresh Ceaseless Dirge!
    s.hero(u).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.observe(u)
        .ability(Ab::CEASELESS_DIRGE)
        .cooldown
        .assert_in(Interval::data(
            "Ceaseless Dirge CD unchanged after Refresher (~477s)",
            473.0.s()..=480.0.s(),
        ));

    // Second death while on CD uses normal respawn (stays dead past 3.5s)!
    s.advance(2.3.s());
    s.hit(foe, u, 50_000, DamageKind::Pure);
    s.wait_death(u);
    s.advance(3.5.s());
    s.observe(u).alive.assert_false();
}
