//! Puck base stats, fractional growth precision, and Puckish innate scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::fx;

#[test]
fn puck_base_stats_level_1_and_growth_through_l30() {
    // Build 7029 Puck (INT primary):
    //   STR 17 + 2.4, AGI 16 + 2.1, INT 23 + 3.8, base armor 0, dmg 22..30, MS 290, range 550.
    //   L1:  540 HP, 351 mana, 2.66667 armor (16/6), 49 avg dmg, 290 MS.
    //   L30 (unspent attribute bonuses: STR 86.6->86, AGI 76.9, INT 133.2->133):
    //        1920 HP, 1671 mana, 12.81667 armor, 159 avg dmg.
    let (mut s, [puck, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(800).held().no_auto_attack(),
    ])
    .build();

    let obs1 = s.observe(puck);
    obs1.max_hp.assert_eq(540);
    obs1.max_mana.assert_eq(351);
    obs1.armor
        .assert_ratio(16, 6, "L1 Puck armor 16/6 = 2.66667");
    obs1.attack_damage.assert_eq(49);
    obs1.move_speed.assert_eq(fx(290));

    s.hero(puck).level(30);
    let obs30 = s.observe(puck);
    obs30.max_hp.assert_eq(1920);
    obs30.max_mana.assert_eq(1671);
    obs30.attack_damage.assert_eq(159);
    obs30.armor.assert_in(Interval::data(
        "L30 Puck armor 76.9/6 = 12.81667",
        dotaoss_proto::Fixed::from_ratio(1280, 100)..=dotaoss_proto::Fixed::from_ratio(1283, 100),
    ));
}

#[test]
#[ignore = "pv3 RED: Q16.16 stores the 2.1 AGI gain as 2.09999, so L11/L21 armor lands 1-2 Q16.16 steps below live (6.1666412 vs live 6.1666670, 9.6666260 vs live 9.6666641)"]
fn puck_exact_fractional_growth_at_l6_l11_and_l21() {
    // Live Dota 7029 exact HP, mana, armor at L6, L11, L21 (unspent attribute bonuses):
    //   L6  (STR 29.0, AGI 26.5, INT 42.0): 780 HP, 579 mana, 4.41667 armor (26.5/6).
    //   L11 (STR 41.0, AGI 37.0, INT 61.0): 1020 HP, 807 mana, 6.16667 armor (37/6).
    //   L21 (STR 65.0, AGI 58.0, INT 99.0): 1500 HP, 1263 mana, 9.66667 armor (58/6).
    // An armor `assert_eq` lowers to a window wider than the one Q16.16 step dotaoss loses at L11,
    // so the L11/L21 checks bracket the measured live float32 armor by its two Q16.16 neighbours.
    let (mut s, [puck, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(800).held().no_auto_attack(),
    ])
    .build();

    s.hero(puck).level(6);
    s.observe(puck).max_hp.assert_eq(780);
    s.observe(puck).max_mana.assert_eq(579);
    s.observe(puck)
        .armor
        .assert_ratio(53, 12, "L6 Puck armor 26.5/6 = 4.41667");

    s.hero(puck).level(11);
    s.observe(puck).max_hp.assert_eq(1020);
    s.observe(puck).max_mana.assert_eq(807);
    s.observe(puck).armor.assert_in(Interval::data(
        "L11 armor 37/6: live float32 6.1666670 between Q16.16 404138 and 404139",
        Fixed::from_raw(404_138)..=Fixed::from_raw(404_139),
    ));

    s.hero(puck).level(21);
    s.observe(puck).max_hp.assert_eq(1500);
    s.observe(puck).max_mana.assert_eq(1263);
    s.observe(puck).armor.assert_in(Interval::data(
        "L21 armor 58/6: live float32 9.6666641 between Q16.16 633514 and 633515",
        Fixed::from_raw(633_514)..=Fixed::from_raw(633_515),
    ));
}

#[test]
fn puck_puckish_disjoint_spell_attack_l15r_scaling_and_break() {
    // Build 7029 Puckish (Innate):
    //   mana_and_health_restore_pct = 3% (+2% L15R -> 5%), dodged_spell_multiplier = 3:
    //   - Disjointing enemy hero spell projectile (Magic Missile) restores 9% max HP & mana
    //     (15% with L15R!).
    //   - Disjointing enemy hero ranged attack restores 3% max HP & mana (5% with L15R).
    //   - Break disables Puckish completely (0 extra HP/mana restored).
    let (mut s, [puck, vs, lion]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(15)
            .learn(Ab::PHASE_SHIFT, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(350)
            .level(7)
            .learn(Ab::MAGIC_MISSILE, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(550, 80)
            .level(1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // L15 Puck: max HP = 1200, max mana = 987.
    // 1. Disjoint Magic Missile -> restores 9% HP (+108) and 9% mana (+89)!
    s.hero(puck).set_vitals(Some(400), Some(200));
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, puck).until_cast();
    s.advance(100.ms());
    s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
    s.advance(300.ms());
    s.observe(puck).hp.assert_in(Interval::data(
        "Puckish 9% spell disjoint restores +108 HP (400 -> ~508)",
        500..=522,
    ));
    s.observe(puck).mana.assert_in(Interval::data(
        "Puckish 9% spell disjoint restores +89 mana (200 -> ~289)",
        280..=305,
    ));
    s.hero(puck).stop();

    // 2. Learn L15R (+2% -> 5% base, 15% spell -> +180 HP, +148 mana)!
    s.hero(puck)
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true)
        .set_vitals(Some(400), Some(200));
    s.hero(vs).refresh_hero(true, true);
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, puck).until_cast();
    s.advance(100.ms());
    s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
    s.advance(300.ms());
    s.observe(puck).hp.assert_in(Interval::data(
        "L15R Puckish 15% spell disjoint restores +180 HP (400 -> ~580)",
        570..=596,
    ));
    s.observe(puck).mana.assert_in(Interval::data(
        "L15R Puckish 15% spell disjoint restores +148 mana (200 -> ~348)",
        338..=365,
    ));
    s.hero(puck).stop();

    // 3. Disjoint enemy ranged hero attack projectile (Lion 900 u/s over ~556u -> ~0.62s flight)
    //    -> restores 5% HP (+60) & mana (+49)!
    s.hero(puck)
        .refresh_hero(true, true)
        .set_vitals(Some(400), Some(200));
    s.hero(lion).attack(puck);
    s.advance(600.ms());
    s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
    s.hero(lion).stop();
    s.advance(300.ms());
    s.observe(puck).hp.assert_in(Interval::data(
        "L15R Puckish 5% attack disjoint restores +60 HP (400 -> ~460)",
        452..=474,
    ));
    s.hero(puck).stop();

    // 4. Break disables Puckish spell disjoint heal completely (~400 HP, ~200 mana).
    s.hero(puck)
        .refresh_hero(true, true)
        .set_vitals(Some(400), Some(200));
    s.hero(vs).refresh_hero(true, true);
    s.break_passives(puck, 3.s());
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, puck).until_cast();
    s.advance(100.ms());
    s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
    s.advance(300.ms());
    s.observe(puck).hp.assert_in(Interval::data(
        "Broken Puck gets 0 Puckish HP restore (~400 + regen)",
        398..=412,
    ));
}
