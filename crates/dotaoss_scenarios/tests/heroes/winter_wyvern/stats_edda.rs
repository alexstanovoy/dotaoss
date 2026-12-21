//! Base stats (L1–L30), L10L damage talent, and Eldwurm's Edda innate for Winter Wyvern.

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::fx;

fn ww() -> Seat {
    Seat::rad(HeroId::WINTER_WYVERN)
}

fn lina_at(x: i32) -> Seat {
    Seat::dire(HeroId::LINA).east(x)
}

#[test]
fn winter_wyvern_base_stats_l1_l15_l30_and_l10l_attack_damage() {
    // Dota 7.42a build 7029: INT primary, STR 22 (+2.5), AGI 16 (+1.7), INT 26 (+3.6),
    // armor 1, dmg 16..23 (avg 19.5 + INT), MS 285, range 450, HP 200+20*STR, Mana 75+12*INT.
    // L1:  HP 640, Mana 387, armor 1+16/6=3.6667, MS 285, avg dmg 45 (42..49).
    // L15: STR 57 -> HP 1340, AGI 39.8 -> armor 7.63, INT 76.4 -> Mana 987, avg dmg 95.
    // L30: STR 94.5 -> HP 2080, AGI 65.3 -> armor 11.88, INT 130.4 -> Mana 1635, avg dmg 149.
    // L10L (TalentSlot::of::<0>()): +30 attack damage -> 179.
    let (mut s, [hero, _foe]) = TestServer::arena([ww(), lina_at(900)]).passive().build();
    s.advance(100.ms());

    s.observe(hero).max_hp.assert_eq(640);
    s.observe(hero).max_mana.assert_eq(387);
    s.observe(hero)
        .armor
        .assert_ratio(22, 6, "L1 WW armor = 1 + 16/6");
    s.observe(hero).move_speed.assert_eq(fx(285));
    s.observe(hero).attack_damage.assert_eq(45);

    s.hero(hero).level(15);
    s.advance(100.ms());
    s.observe(hero).max_hp.assert_eq(1340);
    s.observe(hero).max_mana.assert_eq(987);
    s.observe(hero).armor.assert_in(Interval::data(
        "L15 WW armor = 1 + 39.8/6 = 7.633",
        Fixed::from_ratio(755, 100)..=Fixed::from_ratio(772, 100),
    ));
    s.observe(hero).attack_damage.assert_eq(95);

    s.hero(hero).level(30);
    s.advance(100.ms());
    s.observe(hero).max_hp.assert_eq(2080);
    s.observe(hero).max_mana.assert_eq(1635);
    s.observe(hero).armor.assert_in(Interval::data(
        "L30 WW armor = 1 + 65.3/6 = 11.883",
        Fixed::from_ratio(1180, 100)..=Fixed::from_ratio(1196, 100),
    ));
    s.observe(hero).attack_damage.assert_eq(149);

    s.hero(hero).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(hero).attack_damage.assert_eq(179);
}

#[test]
fn winter_wyvern_l11_and_l21_exact_int_growth_stats() {
    // Control at L1: HP 640, Mana 387, dmg 45 (avg 19 + INT 26).
    // L11 (+10 levels): STR 47 -> HP 1140, AGI 33 -> armor 6.5, INT 26 + 10 * 3.6 -> Mana 819.
    // L21 (+20 levels): STR 72 -> HP 1640, AGI 50 -> armor 9.33, INT 26 + 20 * 3.6 -> Mana 1251.
    // Live Dota 7029's float32 INT lands just under 62 / 98 and truncates like dotaoss's Q16.16:
    // avg dmg 19 + 61 = 80 and 19 + 97 = 116 (logged `act` 80 and 116, matching dotaoss).
    // Exact intervals: `assert_eq` would lower to `+-1` and also accept 81 / 117.
    let (mut s, [hero, _foe]) = TestServer::arena([ww(), lina_at(900)]).passive().build();
    s.advance(100.ms());
    s.observe(hero).max_hp.assert_eq(640);
    s.observe(hero).max_mana.assert_eq(387);
    s.observe(hero).attack_damage.assert_eq(45);

    s.hero(hero).level(11);
    s.advance(100.ms());
    s.observe(hero).max_hp.assert_eq(1140);
    s.observe(hero).max_mana.assert_eq(819);
    s.observe(hero).attack_damage.assert_in(Interval::data(
        "L11 avg dmg 19 + truncated INT 61 = 80, exact",
        80..=80,
    ));

    s.hero(hero).level(21);
    s.advance(100.ms());
    s.observe(hero).max_hp.assert_eq(1640);
    s.observe(hero).max_mana.assert_eq(1251);
    s.observe(hero).attack_damage.assert_in(Interval::data(
        "L21 avg dmg 19 + truncated INT 97 = 116, exact",
        116..=116,
    ));
}

#[test]
#[ignore = "pv3 RED: Winter Wyvern Eldwurm's Edda innate reports ability level 0 instead of 1 on wire (live Dota 7029 reports 1)"]
fn winter_wyvern_eldwurms_edda_innate_level_is_1_at_spawn() {
    // In-test controls passing in both engines: L1 HP 640, unlearned Q level 0.
    // Live Dota 7029 reports innate winter_wyvern_eldwurms_edda at level 1 at spawn.
    let (mut s, [hero, _foe]) = TestServer::arena([ww(), lina_at(900)]).passive().build();
    s.advance(100.ms());
    s.observe(hero).max_hp.assert_eq(640);
    s.observe(hero).ability(Ab::ARCTIC_BURN).level.assert_eq(0);
    s.observe(hero)
        .ability(Ab::ELDWURMS_EDDA)
        .level
        .assert_eq(1);
}
