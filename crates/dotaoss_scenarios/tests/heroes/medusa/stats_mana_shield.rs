//! Base stats, Q16.16 precision, L25L +40 INT talent, and Mana Shield innate
//! (`medusa_mana_shield`, Dota 7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::fx;

#[test]
fn medusa_base_stats_level_1_per_level_growth_and_l25l_int() {
    // Base: AGI hero, STR 0 + 0, AGI 22 + 3.6, INT 26 + 3.6, armor -1, dmg 26..32 (mid 29), MS 275.
    // L1: HP 200, MP 75+26*12=387, ARM -1+22/6=2.666667, DMG 29+22=51.
    // L10: AGI 54.4 (54), INT 58.4 (58) -> HP 200, MP 771, DMG 83.
    // L20: AGI 90.4 (90), INT 94.4 (94) -> HP 200, MP 1203, DMG 119.
    // L30: AGI 126.4 (126), INT 130.4 (130) -> HP 200, MP 1635, DMG 155.
    // L25L (TalentSlot::of::<6>() +40 INT): +480 max mana (1635 -> 2115).
    let (mut s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    s.observe(medusa).max_hp.assert_eq(200);
    s.observe(medusa).max_mana.assert_eq(387);
    s.observe(medusa).move_speed.assert_eq(fx(275));
    s.observe(medusa).attack_damage.assert_eq(51);
    s.observe(medusa).armor.assert_eq(Fixed::from_ratio(16, 6));

    s.hero(medusa).level(10);
    s.advance(100.ms());
    s.observe(medusa).max_hp.assert_eq(200);
    s.observe(medusa).max_mana.assert_eq(771);
    s.observe(medusa).attack_damage.assert_eq(83);

    s.hero(medusa).level(20);
    s.advance(100.ms());
    s.observe(medusa).max_hp.assert_eq(200);
    s.observe(medusa).max_mana.assert_eq(1203);
    s.observe(medusa).attack_damage.assert_eq(119);

    s.hero(medusa).level(30);
    s.advance(100.ms());
    s.observe(medusa).max_hp.assert_eq(200);
    s.observe(medusa).max_mana.assert_eq(1635);
    s.observe(medusa).attack_damage.assert_eq(155);

    // L25L (+40 INT -> +480 mana): train L10 -> L15 -> L20 -> L25L.
    s.hero(medusa)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>());
    s.advance(100.ms());
    s.observe(medusa).max_mana.assert_eq(2115);
}

#[test]
#[ignore = "pv3 RED: Q16.16 3.6 AGI gain truncates L20 armor to 14.06663 and L30 to 20.06661 in dotaoss vs live Dota 7029 14.066664 / 20.066662 (controls L1=2.666667, L6 MP=603/DMG=68 match)"]
fn medusa_exact_l6_l20_l30_q16_precision() {
    // AGI/INT gain = 3.6/lvl:
    // - L1 control: armor -1 + 22/6 = 2.666667 (exact in both).
    // - L6 control: 22+5*3.6 = 40 AGI (dmg midpoint 68 in both), 26+5*3.6 = 44 INT (MP 603 in both).
    // - L20: -1 + 90.4/6 = 14.066667 (live 14.066664 vs dotaoss Q16.16 14.06663).
    // - L30: -1 + 126.4/6 = 20.066667 (live 20.066662 vs dotaoss Q16.16 20.06661).
    let (mut s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    s.observe(medusa).armor.assert_in(Interval::data(
        "L1 Medusa control armor -1+22/6 = 2.666667",
        Fixed::from_raw(174_761)..=Fixed::from_raw(174_764),
    ));

    s.hero(medusa).level(6);
    s.advance(100.ms());
    s.observe(medusa).max_mana.assert_in(Interval::data(
        "L6 Medusa control max_mana = 603",
        603..=603,
    ));
    s.observe(medusa).attack_damage.assert_in(Interval::data(
        "L6 Medusa control attack_damage = 68",
        68..=68,
    ));

    s.hero(medusa).level(20);
    s.advance(100.ms());
    s.observe(medusa).armor.assert_in(Interval::data(
        "L20 Medusa exact armor -1+90.4/6 = 14.066667 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(921_872)..=Fixed::from_raw(921_874),
    ));

    s.hero(medusa).level(30);
    s.advance(100.ms());
    s.observe(medusa).armor.assert_in(Interval::data(
        "L30 Medusa exact armor -1+126.4/6 = 20.066667 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(1_315_088)..=Fixed::from_raw(1_315_090),
    ));
}

#[test]
#[ignore = "pv3 RED: hidden innate medusa_mana_shield wire level is 0 in dotaoss vs 1 on live Dota 7029 (control medusa_split_shot=0)"]
fn medusa_mana_shield_innate_reports_level_1_at_spawn() {
    // Mana Shield (`medusa_mana_shield`) is an innate active at level 1 from spawn.
    let (mut s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: unlearned Split Shot is level 0 in both engines.
    s.observe(medusa).ability(Ab::SPLIT_SHOT).level.assert_eq(0);
    // Innate Mana Shield reports level 1 at spawn on live Dota 7029.
    s.observe(medusa)
        .ability(Ab::MANA_SHIELD)
        .level
        .assert_eq(1);
}

#[test]
fn mana_shield_absorption_level_scaling_unbreakable_and_zero_mana() {
    // Mana Shield (`medusa_mana_shield`):
    // - Absorbs 98% of incoming damage at (2.0 + 0.1 * hero_level) damage per mana.
    // - L1 (2.1 dmg/mana): Bane R4 Brain Sap (300 Pure) -> 6 HP dmg, 294/2.1 = 140 mana spent (387 -> 247).
    // - Unbreakable: under Silver Edge Break, still absorbs 98% (6 HP dmg, 140 mana spent).
    // - L20 (4.0 dmg/mana): Bane R4 Brain Sap (300 Pure) -> 6 HP dmg, 294/4.0 = 73.5 mana spent (1203 -> 1129).
    // - At 0 mana: Tinker R1 Laser (80 Pure) hits HP directly (~78..80 dmg)!
    let (mut s, [medusa, bane, tinker]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA),
        Seat::dire(HeroId::BANE)
            .east(350)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4),
        Seat::dire(HeroId::TINKER)
            .offset(350, 200)
            .level(1)
            .learn(Ab::LASER, 1),
    ])
    .passive()
    .build();

    // 1. L1 Mana Shield (2.1 dmg/mana): 300 Pure Brain Sap -> 6 HP dmg, ~140 mana spent (387 -> ~247).
    let m1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, medusa).until_cast();
    s.observe_damage_since(m1, medusa)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(6);
    s.observe(medusa).mana.assert_in(Interval::data(
        "L1 Medusa mana after 300 Pure (387 - 140 = 247)",
        245..=250,
    ));

    // 2. Unbreakable under Silver Edge Break: still absorbs 98% (6 HP dmg, ~140 mana spent)!
    s.hero(medusa).refresh();
    s.hero(bane).refresh();
    s.apply_silver_edge_break(medusa);
    s.observe(medusa).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, medusa).until_cast();
    s.observe_damage_since(m_brk, medusa)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(6);
    s.observe(medusa).mana.assert_in(Interval::data(
        "Broken L1 Medusa still absorbs 98% (387 - 140 = 247)",
        245..=250,
    ));

    // 3. At L1 with 0 mana: Tinker R1 Laser (80 Pure) hits HP directly (~77..80 HP dmg, minimal L1 regen)!
    s.advance(4.5.s());
    s.hero(medusa).set_pools(100, 0);
    let m0 = s.checkpoint();
    s.hero(tinker)
        .cast_on(Ab::LASER, medusa)
        .until_damage_on(medusa);
    s.observe_damage_since(m0, medusa)
        .by_ability(Ab::LASER)
        .assert_in(Interval::data(
            "L1 0-mana Medusa takes ~full 80 Pure Laser to HP (live 73, dotaoss 74)",
            71..=78,
        ));

    // 4. L20 Mana Shield (4.0 dmg/mana): 300 Pure Brain Sap -> 6 HP dmg, 73.5 mana spent (1203 -> ~1130)!
    s.hero(medusa).level(20).refresh();
    s.hero(bane).refresh();
    let m20 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, medusa).until_cast();
    s.observe_damage_since(m20, medusa)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(6);
    s.observe(medusa).mana.assert_in(Interval::data(
        "L20 Medusa mana after 300 Pure (1203 - 73.5 = ~1130)",
        1127..=1134,
    ));
}
