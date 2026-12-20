//! Base stats (L1–L30), fractional attribute growth, Unstable Current innate (+1%/lvl MS,
//! Break, Yasha additive stacking, Manta illusions), and stat talents (L10R +4 Armor, L15R +12 STR)
//! for Razor.

use dotaoss_proto::{AbilityId as Ab, Fixed, ItemId};
use dotaoss_testkit::{DurationExt, Interval};

use super::{fx, rz_passive_vs_axe};

#[test]
fn razor_l1_base_stats_growth_unstable_current_break_yasha_manta_and_stat_talents() {
    // KV 7029: STR 22 + 2.8/lvl, AGI 24 + 2.8/lvl, INT 21 + 2.2/lvl,
    // HP = 200 + 20 * floor(STR), MP = 75 + 12 * floor(INT),
    // ArmorPhysical 0 (L1 = 4.0), AttackDamage 20..32 (avg 26 + AGI -> L1 50),
    // Base MS 280, Unstable Current innate = +1% MS per hero level (L1 = 282.8, L20 = 336, L30 = 364).
    let (mut s, [r, _axe]) = rz_passive_vs_axe(1, &[], 1200);
    s.advance(100.ms());

    // L1: HP 640, MP 327, armor 4.0, dmg 50, MS 282.8.
    s.observe(r).max_hp.assert_eq(640);
    s.observe(r).max_mana.assert_eq(327);
    s.observe(r).armor.assert_eq(fx(4));
    s.observe(r).attack_damage.assert_eq(50);
    s.observe(r)
        .move_speed
        .assert_eq(Fixed::from_ratio(2828, 10));

    // L10: STR 47.2, AGI 49.2, INT 40.8 -> HP 1140, MP 555, armor 8.2, dmg 75, MS 308 (280*1.10).
    s.hero(r).level(10);
    s.advance(100.ms());
    s.observe(r).max_hp.assert_eq(1140);
    s.observe(r).max_mana.assert_eq(555);
    s.observe(r).armor.assert_in(Interval::data(
        "L10 Razor armor = 49.2/6 = 8.2",
        Fixed::from_ratio(8199, 1000)..=Fixed::from_ratio(8201, 1000),
    ));
    s.observe(r).attack_damage.assert_eq(75);
    s.observe(r).move_speed.assert_eq(fx(308));

    // L20: STR 75.2, AGI 77.2, INT 62.8 -> HP 1700, MP 819, dmg 103, MS 336 (280*1.20).
    s.hero(r).level(20);
    s.advance(100.ms());
    s.observe(r).max_hp.assert_eq(1700);
    s.observe(r).max_mana.assert_eq(819);
    s.observe(r).attack_damage.assert_eq(103);
    s.observe(r).move_speed.assert_eq(fx(336));

    // Break suspends Unstable Current -> drops 336 back to base 280, then restores after Break!
    s.break_passives(r, 2.0.s());
    s.advance(100.ms());
    s.observe(r).broken.assert_true();
    s.observe(r).move_speed.assert_eq(fx(280));
    s.advance(2.2.s());
    s.observe(r).broken.assert_false();
    s.observe(r).move_speed.assert_eq(fx(336));

    // Yasha (+6% MS) stacks additively with Unstable Current (+20%): 280 * 1.26 = 352.8!
    s.hero(r).item(ItemId::YASHA);
    s.advance(100.ms());
    s.observe(r).move_speed.assert_in(Interval::data(
        "L20 Unstable Current (+20%) + Yasha (+6%) additive = 280 * 1.26 = 352.8",
        Fixed::from_ratio(35275, 100)..=Fixed::from_ratio(35285, 100),
    ));

    // Manta illusion inherits Unstable Current (+20%) + Manta (+6%) -> 352.8 MS!
    s.hero(r)
        .drop_item(ItemId::YASHA, dotaoss_testkit::arena_east(-80))
        .item(ItemId::MANTA);
    s.advance(100.ms());
    s.hero(r).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(r, 0);
    s.unit(ill).hold();
    s.observe_unit(ill).move_speed.assert_in(Interval::data(
        "Manta illusion inherits L20 Unstable Current + Manta = 352.8",
        Fixed::from_ratio(35275, 100)..=Fixed::from_ratio(35285, 100),
    ));

    // L30 + L10R (+4 Armor) + L15R (+12 STR -> +240 HP):
    // L30 bare HP 2260 + 240 (L15R) + 200 (Manta +10 STR) = 2700; MP 1083 + 120 (Manta +10 INT) = 1203;
    // L30 MS (with Manta +6% + Unstable Current +30%) = 280 * 1.36 = 380.8!
    s.hero(r)
        .level(30)
        .talent("special_bonus_armor_4")
        .talent("special_bonus_strength_12");
    s.advance(100.ms());
    s.observe(r).max_hp.assert_eq(2700);
    s.observe(r).max_mana.assert_eq(1203);
    s.observe(r).armor.assert_in(Interval::data(
        "L30 + Manta + L10R (+4 armor) = 25.8667",
        Fixed::from_ratio(2586, 100)..=Fixed::from_ratio(2588, 100),
    ));
    s.observe(r).move_speed.assert_in(Interval::data(
        "L30 Unstable Current (+30%) + Manta (+6%) = 280 * 1.36 = 380.8",
        Fixed::from_ratio(38075, 100)..=Fixed::from_ratio(38085, 100),
    ));
}

#[test]
#[ignore = "pv3 RED: Unstable Current innate reports ability_level 0 in dotaoss (live Dota 7029: 1)"]
fn razor_unstable_current_innate_reports_level_one_at_spawn() {
    // Control: Unstable Current is active at L1 (280 * 1.01 = 282.8 MS) in BOTH engines,
    // and live Dota 7029 reports `ability_level.razor_unstable_current = 1` (dotaoss reports 0).
    let (mut s, [r, _axe]) = rz_passive_vs_axe(1, &[], 1200);
    s.advance(100.ms());
    s.observe(r)
        .move_speed
        .assert_eq(Fixed::from_ratio(2828, 10));
    s.observe(r)
        .ability(Ab::UNSTABLE_CURRENT)
        .level
        .assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Q16.16 truncated 2.8 AGI gain drops L21/L26 attack_damage to 105/119 in dotaoss (live Dota 7029: 106/120)"]
fn razor_l21_l26_attack_damage_matches_live_dota_without_q16_drift() {
    // Control: L20 AGI 77.2 -> attack_damage 103, L21 max_hp 1760 & max_mana 855 match in BOTH.
    // At exact integer thresholds L21 (AGI 24 + 20*2.8 = 80.0 -> 26 + 80 = 106) and
    // L26 (AGI 24 + 25*2.8 = 94.0 -> 26 + 94 = 120), Q16.16 truncated 2.8 gain drops 1 damage!
    let (mut s, [r, _axe]) = rz_passive_vs_axe(20, &[], 1200);
    s.advance(100.ms());
    s.observe(r).attack_damage.assert_in(Interval::data(
        "control: L20 exact attack_damage 103",
        103..=103,
    ));

    s.hero(r).level(21);
    s.advance(100.ms());
    s.observe(r).max_hp.assert_in(Interval::data(
        "control: L21 exact max_hp 1760",
        1760..=1760,
    ));
    s.observe(r)
        .max_mana
        .assert_in(Interval::data("control: L21 exact max_mana 855", 855..=855));
    s.observe(r)
        .attack_damage
        .assert_in(Interval::data("L21 exact attack_damage 106", 106..=106));

    s.hero(r).level(26);
    s.advance(100.ms());
    s.observe(r).max_hp.assert_in(Interval::data(
        "control: L26 exact max_hp 2040",
        2040..=2040,
    ));
    s.observe(r)
        .attack_damage
        .assert_in(Interval::data("L26 exact attack_damage 120", 120..=120));
}
