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
    // Note: Q16.16 INT truncation at L6/L11 (dotaoss 77/98 vs live 78/99) is pinned by the named RED
    // `od_attack_damage_int_exact_integers_at_l6_and_l11`.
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
        // L6 & L11 span [dotaoss, live] citing `od_attack_damage_int_exact_integers_at_l6_and_l11` RED.
        let exp_dmg_lo = if lvl == 6 || lvl == 11 {
            26 + int_f32_floor
        } else {
            27 + int_f32_floor
        };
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
            "L1-30 INT avg attack_damage (27.5 + INT; L6/L11 pinned by RED)",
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
        "L15L +0.8% current mana as MS spans [dotaoss 331.0, live 331.696]: fraction pinned by RED od_l15l_current_mana_move_speed_bonus_keeps_fraction",
        fx(331)..=Fixed::from_ratio(331_697, 1000),
    ));

    // At 50% mana (~1043), L15L MS bonus halves: 315 + 1043 * 0.008 = 323.35!
    s.hero(od).set_pools(100, 50);
    s.advance(100.ms());
    s.observe(od).move_speed.assert_in(Interval::data(
        "L15L MS bonus at 50% mana spans [dotaoss 323.0, live 323.352]: fraction pinned by RED od_l15l_current_mana_move_speed_bonus_keeps_fraction",
        fx(323)..=Fixed::from_ratio(323_353, 1000),
    ));
}

#[test]
#[ignore = "pv3 RED: L15L (+0.8% current mana as bonus MS) keeps the fraction on live Dota 7029 (act 331.696 = 315 + 0.008 x 2087 at full mana) while dotaoss truncates the bonus to a whole number (SOFT 331.0)"]
fn od_l15l_current_mana_move_speed_bonus_keeps_fraction() {
    // Positive controls (both engines): L30 + L10L max_mana 2087 and bare 315 MS before L15L.
    // Failing contract: 315 + 0.008 x 2087 = 331.696 (Q16.16 neighbours) on live vs 331.0 in dotaoss.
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
#[ignore = "pv3 RED: Q16.16 INT growth (4.2) truncates avg attack_damage at L6/L11 in dotaoss (77/98; live Dota 7029: 78/99)"]
fn od_attack_damage_int_exact_integers_at_l6_and_l11() {
    // INT = 30 + 4.2*n hits exact integers at L6 (51.0 -> 27+51=78) and L11 (72.0 -> 27+72=99).
    // Control: L1 (INT 30 -> 57..58) and L2 (INT 34.2 -> 61..62) match in both engines.
    // dotaoss Q16.16 truncation produces 77 at L6 and 98 at L11 while live Dota 7029 gives 78 and 99!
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
        "L6 exact INT 51 avg attack_damage (live 78 vs dotaoss 77)",
        78..=78,
    ));

    s.hero(od).level(11);
    s.advance(100.ms());
    s.observe(od).max_mana.assert_in(Interval::data(
        "Control L11 max_mana (72 INT -> 939)",
        939..=939,
    ));
    s.observe(od).attack_damage.assert_in(Interval::data(
        "L11 exact INT 72 avg attack_damage (live 99 vs dotaoss 98)",
        99..=99,
    ));
}

#[test]
#[ignore = "pv3 RED: Equilibrium innate (`obsidian_destroyer_equilibrium`) reports ability_level 0 at spawn in dotaoss (SOFT 0) vs 1 on live Dota 7029 (act 1)"]
fn od_equilibrium_innate_level_is_1_at_spawn() {
    let (s, [od, _foe]) = od_passive_vs_axe(1, &[], 500);
    // In-test control: L1 OD spawns with 620 max_hp in both engines.
    s.observe(od).max_hp.assert_eq(620);
    s.observe(od).ability(Ab::EQUILIBRIUM).level.assert_eq(1);
}
