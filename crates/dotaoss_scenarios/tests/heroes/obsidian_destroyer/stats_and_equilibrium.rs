//! Base stats (L1–30), L10L +200 Mana, L15L 0.8% current mana as MS, and Equilibrium (innate) scenarios.

use dotaoss_proto::{AbilityId as Ab, Fixed, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval};

use super::{fx, od_passive_vs_axe};

#[test]
fn od_base_stats_levels_1_to_30_and_l10l_l15l_talents() {
    // Outworld Destroyer 7.42a build 7029 (Intelligence):
    // STR 21 (+2.7), AGI 17 (+1.6), INT 30 (+4.2), base armor 0, base dmg 23..32 (avg 27.5 -> 27),
    // base HP 200 (20/STR), base mana 75 (12/INT), MS 315, attack_range 450.
    // L10L TalentSlot::of::<0>(): +200 Mana; L15L TalentSlot::of::<2>(): +0.8% current mana as bonus flat MS!
    let (mut s, [od, _foe]) = od_passive_vs_axe(1, &[], 500);
    s.observe(od).move_speed.assert_eq(fx(315));

    let (mut str_f, mut int_f) = (21.0f32, 30.0f32);
    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(od).level(lvl);
            s.advance(100.ms());
            str_f += 2.7f32;
            int_f += 4.2f32;
        }
        let n = i32::from(lvl - 1);
        let sf = str_f.floor() as i32;
        let int_exact = (300 + n * 42) / 10;
        let int_f32_floor = int_f.floor() as i32;
        let exp_hp = 200 + sf * 20;
        let exp_mana = 75 + int_exact * 12;
        let exp_dmg_lo = 27 + int_f32_floor;
        let exp_dmg_hi = 28 + int_f32_floor;
        let armor_num = 170 + 16 * n;
        let exp_armor_raw = (i64::from(armor_num) * 65536 / 60) as i32;
        let lo_armor = Fixed {
            raw: exp_armor_raw - 4,
        };
        let hi_armor = Fixed {
            raw: exp_armor_raw + 4,
        };
        s.observe(od)
            .max_hp
            .assert_in(Interval::data("L1-30 STR max_hp", exp_hp..=exp_hp));
        s.observe(od)
            .max_mana
            .assert_in(Interval::data("L1-30 INT max_mana", exp_mana..=exp_mana));
        s.observe(od).attack_damage.assert_in(Interval::data(
            "L1-30 INT avg attack_damage (27.5 + INT)",
            exp_dmg_lo..=exp_dmg_hi,
        ));
        s.observe(od)
            .armor
            .assert_in(Interval::data("L1-30 AGI armor", lo_armor..=hi_armor));
    }

    // L10L TalentSlot::of::<0>(): +200 max_mana (L30 1887 -> 2087)!
    s.hero(od).talent(TalentSlot::of::<0>()).set_pools(100, 100);
    s.advance(100.ms());
    s.observe(od).max_mana.assert_eq(2087);

    // L15L TalentSlot::of::<2>(): +0.8% current mana as flat MS -> 315 + 2087 * 0.008 = 331.696!
    s.hero(od).talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    s.observe(od).move_speed.assert_in(Interval::data(
        "L15L +0.8% current mana as MS: 315 + 2087 * 0.008",
        Fixed::from_ratio(331_695, 1000)..=Fixed::from_ratio(331_697, 1000),
    ));

    // At 50% mana (~1043), L15L MS bonus halves: 315 + 1043 * 0.008 = 323.35!
    s.hero(od).set_pools(100, 50);
    s.advance(100.ms());
    s.observe(od).move_speed.assert_in(Interval::data(
        "L15L MS bonus at 50% mana (half of 2087 is 1043.5 here, and 1043 is what live can set)",
        Fixed::from_ratio(323_351, 1000)..=Fixed::from_ratio(323_357, 1000),
    ));
}

#[test]
fn od_l15l_current_mana_move_speed_bonus_keeps_fraction() {
    // Positive controls (both engines): L30 + L10L max_mana 2087 and bare 315 MS before L15L.
    // 315 + 0.008 x 2087 = 331.696 (Q16.16 neighbours) on live.
    let (mut s, [od, _foe]) = od_passive_vs_axe(30, &[], 800);
    s.hero(od).talent(TalentSlot::of::<0>()).set_pools(100, 100);
    s.advance(100.ms());
    s.observe(od).max_mana.assert_eq(2087);
    s.observe(od).move_speed.assert_eq(fx(315));

    s.hero(od).talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    s.observe(od).move_speed.assert_in(Interval::data(
        "315 + 0.008 x 2087 = 331.696 (two Q16.16 neighbours)",
        Fixed::from_ratio(331_695, 1000)..=Fixed::from_ratio(331_697, 1000),
    ));
}

#[test]
fn od_attack_damage_int_exact_integers_at_l6_and_l11() {
    // INT = 30 + 4.2*n hits exact integers at L6 (51.0 -> 27+51=78) and L11 (72.0 -> 27+72=99).
    // Control: L1 (INT 30 -> 57..58) and L2 (INT 34.2 -> 61..62) match in both engines.
    let (mut s, [od, _foe]) = od_passive_vs_axe(1, &[], 500);
    s.observe(od)
        .attack_damage
        .assert_in(Interval::data("Control L1 avg attack_damage (57)", 57..=58));

    s.hero(od).level(6);
    s.advance(100.ms());
    s.observe(od).max_mana.assert_in(Interval::data(
        "Control L6 max_mana (51 INT -> 687)",
        687..=687,
    ));
    s.observe(od).attack_damage.assert_in(Interval::data(
        "L6 exact INT 51 avg attack_damage (live 78)",
        78..=78,
    ));

    s.hero(od).level(11);
    s.advance(100.ms());
    s.observe(od).max_mana.assert_in(Interval::data(
        "Control L11 max_mana (72 INT -> 939)",
        939..=939,
    ));
    s.observe(od).attack_damage.assert_in(Interval::data(
        "L11 exact INT 72 avg attack_damage (live 99)",
        99..=99,
    ));
}

#[test]
fn od_equilibrium_innate_level_is_1_at_spawn() {
    let (s, [od, _foe]) = od_passive_vs_axe(1, &[], 500);
    // In-test control: L1 OD spawns with 620 max_hp in both engines.
    s.observe(od).max_hp.assert_eq(620);
    s.observe(od).ability(Ab::EQUILIBRIUM).level.assert_eq(1);
}

/// Parity contract (code audit): Outworld Destroyer's Manta illusions inherit the L15L Equilibrium `+0.8%`
/// current-mana-as-MS talent (`stats/mod.rs:2182` gates it on `!wearer.illusion`).
#[test]
#[ignore = "pv3 RED: R4-050 Outworld Destroyer Manta illusion loses Equilibrium L15L mana-as-MS bonus (stats/mod.rs:2182)"]
fn od_manta_illusion_inherits_equilibrium_l15l_mana_as_ms() {
    use dotaoss_proto::ItemId;

    let (mut s, [od, _foe]) = od_passive_vs_axe(18, &[], 800);
    s.hero(od)
        .item(ItemId::MANTA)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .set_pools(100, 100);
    s.advance(100.ms());
    let real_ms = s.view(od).move_speed;
    assert!(
        real_ms >= fx(340),
        "control: L18 OD + Manta + L15L has >= 340 MS (got {real_ms})"
    );
    s.hero(od).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(od, 0);
    let ill_ms = s.unit_view(ill).move_speed;
    assert!(
        ill_ms >= real_ms - Fixed::from_int(3) && ill_ms <= real_ms + Fixed::from_int(3),
        "OD Manta illusion must inherit L15L Equilibrium mana-as-MS (real_ms={real_ms}, ill_ms={ill_ms})"
    );
}
