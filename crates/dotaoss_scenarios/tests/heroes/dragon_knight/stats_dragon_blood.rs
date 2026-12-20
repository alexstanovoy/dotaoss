//! Base stats, per-level growth, L10R damage, L15L HP, L25R Dragon Blood, EDF 1.5x amp, and Break (build 7029).

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::{dk_passive_vs, fx};

#[test]
fn dragon_knight_base_stats_growth_l10r_damage_l15l_hp_and_l25r_dragon_blood() {
    // Build 7029: STR primary, STR 21 (+3.2), AGI 14 (+2.0), INT 18 (+1.7),
    // base armor 0.0 (AGI 14/6 = 2.333) + Dragon Blood innate L1 (2.0 + 0.5*1 = 2.5) = 29/6 (4.83333),
    // damage 34..=40 (+21 STR -> avg 58), MS 310, HP 120+21*22 = 582? wait: 200+21*22 = 662? Check: 120 + 21*22 = 582 vs 200:
    // base HP 120? No, data.rs has health: 200 -> 120 + 21*22 = 582 (or 200 + 21*22 = 662? Let's check exact 582 vs 662:
    // Bristleback had health 120 + 22*22 = 604; Dark Willow had health 200? Wait: 19*22 = 418, 580 - 418 = 162? No, 120+418=538, 120+... wait:
    // Hero base health is 120 + 22*STR: 120 + 21*22 = 582! Wait Dark Willow was 19*22+120=538? No DW was 580 = 162? No 120 + 19*22 = 538 + 42? No, 200+19*20=580 -> 20 HP per STR? Wait 19*22=418, 200+380=580! Wait: 7.42a is 22 HP/STR + 120 base -> DW STR 19: 120 + 418 = 538? NO DW L1 was 580, L2 was 620 (+40 for +2.0 STR = 20 HP/STR + 200 base!!).
    // YES! 20 HP/STR + 200 base!
    // DK L1: HP = 200 + 21*20 = 620, Mana = 75 + 18*12 = 291, MS = 310, dmg = 37 + 21 = 58, armor = 14/6 + 2.5 = 29/6.
    let (mut s, [dk, _]) = dk_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(dk).max_hp.assert_eq(620);
    s.observe(dk).max_mana.assert_eq(291);
    s.observe(dk).move_speed.assert_eq(fx(310));
    s.observe(dk).attack_damage.assert_eq(58);
    s.observe(dk)
        .armor
        .assert_ratio(29, 6, "L1 DK armor 14/6 + 2.5 Dragon Blood");
    s.observe(dk).ability(Ab::DRAGON_BLOOD).level.assert_eq(1);

    // Level 2: STR 24.2 (floor 24 -> 680 HP, 61 dmg), AGI 16 (16/6), INT 19.7 (floor 19 -> 303 mana),
    // Dragon Blood = 2.0 + 0.5*2 = 3.0 -> armor = 16/6 + 3 = 17/3.
    s.hero(dk).level(2);
    s.observe(dk).max_hp.assert_eq(680);
    s.observe(dk).max_mana.assert_eq(303);
    s.observe(dk).attack_damage.assert_eq(61);
    s.observe(dk)
        .armor
        .assert_ratio(17, 3, "L2 DK armor 16/6 + 3.0 Dragon Blood");

    // Level 10: STR 21 + 9*3.2 = 49.8 (floor 49 -> 1180 HP, 86 dmg), AGI 32 (16/3),
    // Dragon Blood = 2.0 + 5.0 = 7.0 -> armor = 16/3 + 7 = 37/3.
    s.hero(dk).level(10);
    s.observe(dk).max_hp.assert_eq(1180);
    s.observe(dk).attack_damage.assert_eq(86);
    s.observe(dk)
        .armor
        .assert_ratio(37, 3, "L10 DK armor 32/6 + 7.0 Dragon Blood");

    // Break at L10 removes all 7.0 Dragon Blood armor -> 32/6 = 16/3!
    s.hero(dk).break_passives(2.s());
    s.observe(dk)
        .armor
        .assert_ratio(16, 3, "Broken L10 DK armor 32/6 only");
    s.advance(2.2.s());
    s.observe(dk)
        .armor
        .assert_ratio(37, 3, "L10 DK armor restored after Break");

    // L10R (+12 Attack Damage): 86 -> 98.
    s.hero(dk).talent("special_bonus_attack_damage_12");
    s.observe(dk).attack_damage.assert_eq(98);

    // L15L (+300 HP): at L15 STR = 21 + 14*3.2 = 65.8 (floor 65 -> 1500 + 300 = 1800 HP).
    s.hero(dk).level(15).talent("special_bonus_hp_300");
    s.observe(dk).max_hp.assert_eq(1800);

    // L25 + L25R (+12 Dragon Blood armor & HP regen):
    // AGI = 14 + 24*2 = 62 (31/3 armor), Dragon Blood = 2 + 12.5 + 12 = 26.5 -> total 31/3 + 53/2 = 221/6.
    s.hero(dk)
        .level(25)
        .talent("special_bonus_unique_dragon_knight")
        .learn(Ab::ELDER_DRAGON_FORM, 3);
    s.observe(dk)
        .armor
        .assert_ratio(221, 6, "L25+L25R DK armor 62/6 + 26.5 Dragon Blood");

    // Elder Dragon Form boosts Dragon Blood by +50% (26.5 * 1.5 = 39.75 -> 31/3 + 159/4 = 601/12 = 50.0833)!
    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.observe(dk)
        .armor
        .assert_ratio(601, 12, "EDF L25+L25R DK armor 62/6 + 39.75 Dragon Blood");
}

#[test]
#[ignore = "pv3 RED: Q16.16 STR growth truncation gives 73/89 attack damage at L6/L11 vs 74/90"]
fn dragon_knight_exact_integer_growth_at_l6_and_l11() {
    // STR = 21 + 3.2*(L-1): L1 = 21.0 (58 dmg, control), L6 = 37.0 (940 HP, 74 dmg), L11 = 53.0 (1260 HP, 90 dmg).
    // INT = 18 + 1.7*(L-1): L11 = 35.0 (495 mana).
    // Live Dota 7029 gives exact 74 / 90 attack damage; dotaoss truncates 3.2 in Q16.16 -> 73 / 89.
    let (mut s, [dk, _]) = dk_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(dk).max_hp.assert_eq(620);
    s.observe(dk).max_mana.assert_eq(291);
    s.observe(dk).attack_damage.assert_eq(58);

    // Exact: the oracle's whole-point slack would also accept dotaoss's 73 / 89.
    s.hero(dk).level(6);
    s.observe(dk).max_hp.assert_eq(940);
    s.observe(dk).attack_damage.assert_in(Interval::exact(74));

    s.hero(dk).level(11);
    s.observe(dk).max_hp.assert_eq(1260);
    s.observe(dk).max_mana.assert_eq(495);
    s.observe(dk).attack_damage.assert_in(Interval::exact(90));
}

#[test]
fn dragon_blood_hp_regen_normal_dragon_form_l25r_and_break() {
    // L10 DK: STR 49.8 (floor 49 -> 4.9 HP/s) + base 0.25 = 5.15/s.
    //   Normal Dragon Blood: +7.0/s -> 12.15/s * 4s = 48.6 HP.
    //   EDF (+50% Dragon Blood): +10.5/s -> 15.65/s * 4s = 62.6 HP.
    //   Broken: +0.0/s -> 5.15/s * 4s = 20.6 HP.
    let (mut s, [dk, _]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(10)
            .skills(&[(Ab::ELDER_DRAGON_FORM, 1)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // 1. Normal L10 HP regen over 4.0s (~48.6 HP).
    s.set_hp(dk, 200);
    let hp0 = s.observe(dk).hp;
    s.advance(4.s());
    (s.observe(dk).hp - hp0).assert_in(Interval::data("L10 DK normal HP regen over 4s", 46..=51));

    // 2. Broken L10 HP regen over 4.0s (~20.6 HP).
    s.set_hp(dk, 200);
    s.hero(dk).break_passives(4.5.s());
    let hp_br = s.observe(dk).hp;
    s.advance(4.s());
    (s.observe(dk).hp - hp_br).assert_in(Interval::data("L10 DK Broken HP regen over 4s", 19..=23));
    s.advance(600.ms());

    // 3. Elder Dragon Form (+50% Dragon Blood -> ~62.6 HP over 4.0s).
    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.set_hp(dk, 200);
    let hp_edf = s.observe(dk).hp;
    s.advance(4.s());
    (s.observe(dk).hp - hp_edf).assert_in(Interval::data("L10 DK EDF HP regen over 4s", 60..=66));
}
