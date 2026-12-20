//! Marci Universal base stats, L1–L30 growth, exact fractional growth (L6/L11/L21),
//! Universal floored-attribute damage parity, and Special Delivery innate (build 7029).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_testkit::Interval;

use super::{fx, marci_passive_vs};

#[test]
fn marci_base_stats_level_1_and_growth_through_l30() {
    // Build 7029: Universal (0.45 * sum(STR+AGI+INT)), base STR 23 (+3.2), AGI 22 (+2.2), INT 19 (+1.9),
    // base armor 0.0, base dmg 29..=33 (+0.45 * 64 = +28.8 -> 57..=61, avg 59), MS 315,
    // HP 200 + 23*20 = 660, Mana 75 + 19*12 = 303.
    let (mut s, [marci, _]) = marci_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(marci).max_hp.assert_eq(660);
    s.observe(marci).max_mana.assert_eq(303);
    s.observe(marci).move_speed.assert_eq(fx(315));
    s.observe(marci).attack_damage.assert_eq(59);
    s.observe(marci)
        .armor
        .assert_ratio(22, 6, "L1 Marci armor 0 + 22/6");
    s.observe(marci)
        .ability(Ab::MARCI_SPECIAL_DELIVERY)
        .level
        .assert_eq(1);
    s.observe(marci)
        .ability(Ab::MARCI_DISPOSE)
        .level
        .assert_eq(0);

    // L2: STR 26.2 (floor 26 -> 720 HP), INT 20.9 (floor 20 -> 315 mana).
    s.hero(marci).level(2);
    s.observe(marci).max_hp.assert_eq(720);
    s.observe(marci).max_mana.assert_eq(315);

    // L10: STR 23+9*3.2 = 51.8 (floor 51 -> 1220 HP), INT 19+9*1.9 = 36.1 (floor 36 -> 507 mana).
    s.hero(marci).level(10);
    s.observe(marci).max_hp.assert_eq(1220);
    s.observe(marci).max_mana.assert_eq(507);

    // L25: STR 23+24*3.2 = 99.8 (floor 99 -> 2180 HP), INT 19+24*1.9 = 64.6 (floor 64 -> 843 mana).
    s.hero(marci).level(25);
    s.observe(marci).max_hp.assert_eq(2180);
    s.observe(marci).max_mana.assert_eq(843);

    // L30: STR 115.8 (floor 115 -> 2500 HP), INT 74.1 (floor 74 -> 963 mana).
    s.hero(marci).level(30);
    s.observe(marci).max_hp.assert_eq(2500);
    s.observe(marci).max_mana.assert_eq(963);
}

#[test]
#[ignore = "pv3 RED: dotaoss computes Universal hero damage from unfloored attributes (L20 122 vs live 121, L30 155 vs live 154)"]
fn marci_universal_l30_damage_uses_floored_attributes() {
    // Live Dota 7029 sums FLOORED attributes before the 0.45 Universal factor:
    //   L20: 83 + 63 + 55 = 201 -> 90.45 -> 31 + 90 = 121 (dotaoss: 202.7 * 0.45 = 91.2 -> 122);
    //   L30: 115 + 85 + 74 = 274 -> 123.3 -> 31 + 123 = 154 (dotaoss: 275.7 * 0.45 = 124.07 -> 155).
    // Whole-point `assert_eq` lowers to a +-1 window on live that also accepts dotaoss's value, so
    // the damage checks use exact single-value intervals.
    let (mut s, [marci, _]) = marci_passive_vs(HeroId::LION, 900, 1, &[]);
    // Positive control at L1 (integral attributes, passes in both engines).
    s.observe(marci).attack_damage.assert_eq(59);

    s.hero(marci).level(20);
    s.observe(marci).attack_damage.assert_in(Interval::data(
        "L20 floored 83 + 63 + 55 = 201 * 0.45 = 90.45 + avg base 31 = 121",
        121..=121,
    ));

    s.hero(marci).level(30);
    s.observe(marci).max_hp.assert_eq(2500);
    s.observe(marci).attack_damage.assert_in(Interval::data(
        "L30 floored 115 + 85 + 74 = 274 * 0.45 = 123.3 + avg base 31 = 154",
        154..=154,
    ));
}

#[test]
#[ignore = "pv3 RED: Q16.16 stores the 2.2 AGI gain as 2.19999, so L6/L21 armor lands one Q16.16 step low (5.4999847 vs live 5.5000010, 10.9999847 vs live 11.0000029)"]
fn marci_exact_fractional_universal_growth_at_l6_l11_and_l21() {
    // STR +3.2/lvl, AGI +2.2/lvl, INT +1.9/lvl hit exact integers at:
    //   L6:  STR 39 (980 HP), AGI 33 (armor 33/6 = 5.5), INT 28.5 (floor 28 -> 411 mana), dmg 76
    //   L11: STR 55 (1300 HP), AGI 44 (armor 44/6 = 7.33333), INT 38 (531 mana), dmg 92
    //   L21: STR 87 (1940 HP), AGI 66 (armor 66/6 = 11.0), INT 57 (759 mana), dmg 125
    let (mut s, [marci, _]) = marci_passive_vs(HeroId::LION, 900, 1, &[]);
    // Positive control at L1 (passes in both engines).
    s.observe(marci).max_hp.assert_eq(660);
    s.observe(marci).attack_damage.assert_eq(59);

    s.hero(marci).level(6);
    s.observe(marci).max_hp.assert_eq(980);
    s.observe(marci).max_mana.assert_eq(411);
    s.observe(marci).attack_damage.assert_eq(76);
    // Live float32 accumulation lands just above the integer AGI; dotaoss lands one Q16.16 step
    // below it, inside the armor `assert_eq` window, so bracket the live value instead.
    s.observe(marci).armor.assert_in(Interval::data(
        "L6 armor 33/6: live float32 5.5000010 between Q16.16 360448 and 360449",
        Fixed::from_raw(360_448)..=Fixed::from_raw(360_449),
    ));

    s.hero(marci).level(11);
    s.observe(marci).max_hp.assert_eq(1300);
    s.observe(marci).max_mana.assert_eq(531);
    s.observe(marci).attack_damage.assert_eq(92);
    s.observe(marci)
        .armor
        .assert_ratio(44, 6, "L11 Marci armor 44/6");

    s.hero(marci).level(21);
    s.observe(marci).max_hp.assert_eq(1940);
    s.observe(marci).max_mana.assert_eq(759);
    s.observe(marci).attack_damage.assert_eq(125);
    s.observe(marci).armor.assert_in(Interval::data(
        "L21 armor 66/6: live float32 11.0000029 between Q16.16 720896 and 720897",
        Fixed::from_raw(720_896)..=Fixed::from_raw(720_897),
    ));
}
