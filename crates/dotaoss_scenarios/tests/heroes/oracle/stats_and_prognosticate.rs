//! Oracle base stats, level growth, Prognosticate innate, Diviner's Deck gate, and CDR stacking.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, fixed};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::{duel, lina_foe, oracle_base, sven_ally, trio};

#[test]
fn base_stats_l1_growth_and_prognosticate_innate() {
    // Build 7029 L1 Oracle: 20 STR (+2.2), 15 AGI (+1.7), 26 INT (+3.6), 1 base armor, 295 MS,
    // 13..=19 base damage + 26 INT = 39..=45, 625 range.
    // max_hp = 200 + 20*20 = 600, max_mana = 75 + 26*12 = 387, armor = 1 + 15/6 = 7/2 exact.
    let (mut s, [oracle, _]) =
        TestServer::arena([Seat::rad(HeroId::ORACLE).disarmed(), lina_foe(600)])
            .passive()
            .build();

    s.wait_effect(oracle, Ef::ORACLE_PROGNOSTICATE);
    s.observe(oracle)
        .has_effect(Ef::ORACLE_PROGNOSTICATE)
        .assert_true();
    s.observe(oracle).max_hp.assert_eq(600);
    s.observe(oracle).max_mana.assert_eq(387);
    s.observe(oracle).armor.assert_ratio(7, 2, "1 + 15 AGI / 6");
    s.observe(oracle).move_speed.assert_eq(fixed!(295));
    s.observe(oracle)
        .attack_damage
        .assert_in(Interval::data("13..=19 base + 26 INT", 39..=45));

    // L10 (+9 levels): STR = 20 + floor(19.8) = 39 -> 200 + 39*20 = 980 HP;
    // INT = 26 + floor(32.4) = 58 -> 75 + 58*12 = 771 mana;
    // AGI = 15 + 9*1.7 = 30.3 -> armor = 1 + 30.3/6 = 6.05.
    s.hero(oracle).level(10);
    s.observe(oracle).max_hp.assert_eq(980);
    s.observe(oracle).max_mana.assert_eq(771);
    s.observe(oracle).armor.assert_in(Interval::data(
        "L10 Oracle armor (1 + 30.3/6 = 6.05)",
        Fixed::try_from_ratio(604, 100).unwrap()..=Fixed::try_from_ratio(606, 100).unwrap(),
    ));

    // L11 (+10 levels): STR = 20 + 22 = 42 -> 1040 HP; INT = 26 + 36 = 62 -> 819 mana;
    // AGI = 15 + 17 = 32 exact -> armor = 1 + 32/6 = 19/3 exact.
    s.hero(oracle).level(11);
    s.observe(oracle).max_hp.assert_eq(1040);
    s.observe(oracle).max_mana.assert_eq(819);
    s.observe(oracle)
        .armor
        .assert_ratio(19, 3, "1 + 32 AGI / 6");
}

#[test]
fn prognosticate_innate_survives_break() {
    let (mut s, [oracle, _]) = duel(oracle_base(10), lina_foe(600));
    s.wait_effect(oracle, Ef::ORACLE_PROGNOSTICATE);
    s.break_passives(oracle, 3.s());
    s.advance(500.ms());
    s.observe(oracle)
        .has_effect(Ef::ORACLE_PROGNOSTICATE)
        .assert_true();
}

#[test]
fn diviners_deck_inactive_without_scepter() {
    let (mut s, [oracle, _]) = duel(oracle_base(12), lina_foe(600));
    s.advance(500.ms());
    for card in [
        Ef::ORACLE_DECK_DEATH,
        Ef::ORACLE_DECK_THE_FOOL,
        Ef::ORACLE_DECK_THE_WORLD,
        Ef::ORACLE_DECK_THE_LOVERS,
        Ef::ORACLE_DECK_THE_TOWER,
    ] {
        s.observe(oracle).has_effect(card).assert_false();
    }
}

#[test]
fn flat_talent_cdr_applies_before_octarine_percentage_cdr() {
    // Octarine Core = 20% CDR.
    // Purifying Flames base CD 2.5s + L20L (-1s) = 1.5s -> * 0.8 = 1.2s.
    let (mut s, [oracle, ally, _]) = trio(
        oracle_base(20)
            .learn(Ab::PURIFYING_FLAMES, 4)
            .item("item_octarine_core"),
        sven_ally(250),
        lina_foe(600),
    );
    s.hero(oracle).talent("special_bonus_unique_oracle_5");

    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.observe(oracle)
        .ability(Ab::PURIFYING_FLAMES)
        .cooldown
        .assert_in(Interval::data(
            "(2.5s - 1.0s) * 0.8 = 1.2s",
            1050.ms()..=1200.ms(),
        ));

    // False Promise L3 base CD 60s + L20R (-20s) = 40s -> * 0.8 = 32.0s.
    let (mut s2, [oracle2, ally2, _]) = trio(
        oracle_base(20)
            .learn(Ab::FALSE_PROMISE, 3)
            .item("item_octarine_core"),
        sven_ally(250),
        lina_foe(600),
    );
    s2.hero(oracle2).talent("special_bonus_unique_oracle_6");

    s2.hero(oracle2)
        .cast_on(Ab::FALSE_PROMISE, ally2)
        .until_cast();
    s2.observe(oracle2)
        .ability(Ab::FALSE_PROMISE)
        .cooldown
        .assert_in(Interval::data(
            "(60s - 20s) * 0.8 = 32.0s",
            31800.ms()..=32000.ms(),
        ));
}
