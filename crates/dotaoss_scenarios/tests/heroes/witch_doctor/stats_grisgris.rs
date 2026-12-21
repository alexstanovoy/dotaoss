//! Base stats, per-level growth, Q16.16 precision, L10L +175 HP, Manta illusion, and Gris-Gris
//! innate (`witch_doctor_gris_gris`, Dota 7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::fx;

#[test]
fn witch_doctor_base_stats_level_1_per_level_growth_l10l_hp_and_manta_illusion() {
    // Base: Intelligence, STR 20 + 2.1, AGI 13 + 1.4, INT 22 + 3.1, armor 0, dmg 26..36 (mid 31),
    // MS 300, attack range 550.
    // L1: HP 200+20*20=600, MP 75+22*12=339, DMG 31+22=53, ARM 13/6=2.166667.
    // L10: STR 38.9, AGI 25.6, INT 49.9 -> HP 960, MP 663, DMG 80.
    // L10L (+175 HP): HP 1135.
    // L20: STR 59.9, INT 80.9 -> HP 1380+175=1555, MP 1035, DMG 111.
    // L30: STR 80.9, INT 111.9 -> HP 1800+175=1975, MP 1407, DMG 142.
    let (mut s, [wd, _]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    s.observe(wd).max_hp.assert_eq(600);
    s.observe(wd).max_mana.assert_eq(339);
    s.observe(wd).move_speed.assert_eq(fx(300));
    s.observe(wd).attack_damage.assert_eq(53);
    s.observe(wd).armor.assert_eq(Fixed::from_ratio(13, 6));
    s.observe(wd)
        .ability(Ab::PARALYZING_CASK)
        .level
        .assert_eq(0);

    s.hero(wd).level(10);
    s.advance(100.ms());
    s.observe(wd).max_hp.assert_eq(960);
    s.observe(wd).max_mana.assert_eq(663);
    s.observe(wd).attack_damage.assert_eq(80);

    // L10L (+175 HP).
    s.hero(wd).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(wd).max_hp.assert_eq(1135);

    s.hero(wd).level(20);
    s.advance(100.ms());
    s.observe(wd).max_hp.assert_eq(1555);
    s.observe(wd).max_mana.assert_eq(1035);
    s.observe(wd).attack_damage.assert_eq(111);

    s.hero(wd).level(30);
    s.advance(100.ms());
    s.observe(wd).max_hp.assert_eq(1975);
    s.observe(wd).max_mana.assert_eq(1407);
    s.observe(wd).attack_damage.assert_eq(142);

    // Manta Style (+10 STR/INT, +26 AGI, +6% MS): illusion inherits base INT dmg (142+10=152) & MS (318).
    s.hero(wd).item("item_manta").refresh();
    s.advance(100.ms());
    s.hero(wd).use_item("item_manta").until_cast();
    s.advance(250.ms());
    s.observe(s.illusion(wd, 0)).move_speed.assert_eq(fx(318));
    s.observe(s.illusion(wd, 0)).attack_damage.assert_eq(152);
}

#[test]
#[ignore = "pv3 RED: innate witch_doctor_gris_gris wire level is 0 in dotaoss vs 1 on live Dota 7029 (control witch_doctor_paralyzing_cask=0)"]
fn witch_doctor_gris_gris_innate_reports_level_1_at_spawn() {
    let (s, [wd, _]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    // Control: unlearned Paralyzing Cask is level 0 in both engines.
    s.observe(wd)
        .ability(Ab::PARALYZING_CASK)
        .level
        .assert_eq(0);
    s.observe(wd).ability(Ab::GRIS_GRIS).level.assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Q16.16 1.4 AGI gain truncates L20/L30 armor to 6.59997 / 8.93330 in dotaoss vs live Dota 7029 6.600000 / 8.933333 (L1 control=2.166667 and L11 HP=1020/MP=711 match)"]
fn witch_doctor_exact_l20_l30_armor_q16_precision() {
    // Q16.16 truncation of 1.4 AGI/lvl:
    // L1 control: HP 600, MP 339, DMG 53, ARM 13/6 = 2.166667.
    // L11 control: HP 1020, MP 711 match in both engines.
    // L20: armor = 39.6/6 = 6.600000 (live 6.600000 vs dotaoss 6.59997).
    // L30: armor = 53.6/6 = 8.933333 (live 8.933333 vs dotaoss 8.93330).
    let (mut s, [wd, _]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    // L1 controls match in both engines.
    s.observe(wd).max_hp.assert_eq(600);
    s.observe(wd).max_mana.assert_eq(339);
    s.observe(wd).attack_damage.assert_eq(53);
    s.observe(wd).armor.assert_eq(Fixed::from_ratio(13, 6));

    s.hero(wd).level(11);
    s.advance(100.ms());
    s.observe(wd).max_hp.assert_eq(1020);
    s.observe(wd).max_mana.assert_eq(711);

    s.hero(wd).level(20);
    s.advance(100.ms());
    // 6.60 in Q16.16 = 432537.6 -> bracket [432537, 432539] excludes dotaoss 432536.
    s.observe(wd).armor.assert_in(Interval::data(
        "L20 Witch Doctor exact armor 39.6/6 = 6.600000 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(432_537)..=Fixed::from_raw(432_539),
    ));

    s.hero(wd).level(30);
    s.advance(100.ms());
    // 8.933333 in Q16.16 = 585454.9 -> bracket [585454, 585456] excludes dotaoss 585453.
    s.observe(wd).armor.assert_in(Interval::data(
        "L30 Witch Doctor exact armor 53.6/6 = 8.933333 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(585_454)..=Fixed::from_raw(585_456),
    ));
}
