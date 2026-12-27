//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Metamorphic Mandible
//! (`item_metamorphic_mandible`, Tier 2 `pool_a` neutral artifact).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Metamorphic Mandible (`item_metamorphic_mandible`, T2 artifact, 30s CD, 5.0s duration, basic dispellable):
/// - Active (`modifier_metamorphic_mandible_active`):
///   - `+40%` multiplicative Magic Resistance (`400` Dagon on 26.5% MR AM drops from `294` -> `176`).
///   - `+15%` move speed (`315 * 1.15 = 362.25 -> 362..=363`).
///   - `-30%` TOTAL armor (base 6.1667 + Platemail 10 = 16.1667 -> `16.1667 * 0.70 = 11.3167`, NOT only base!).
/// - Multi-beat duration timeline (+0.5s, +3.5s active, +5.3s expired).
/// - Basic dispel removes buff early; Mute blocks active, Silence allows active!
#[test]
fn metamorphic_mandible_active_mr_ms_total_armor_duration_dispel_and_mute() {
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_platemail") // +10 bonus armor -> total armor 6.1667 + 10 = 16.1667!
            .item("item_heart")
            .neutral(
                2,
                "item_metamorphic_mandible",
                Some(dotaoss_core::item_by_key("item_enhancement_brawny").unwrap()),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_dagon"),
    ])
    .passive()
    .build();

    // Baseline L1 Anti-Mage + Platemail: MS 315, armor 16.1667, MR 26.5% (12 INT -> 25 + 1.5 = 26.5%).
    // Dagon 1 (400 Magical) deals 400 * 0.735 = 294!
    s.observe(am).move_speed.assert_eq(Fixed::from_int(315));
    s.observe(am).armor.assert_in(Interval::data(
        "L1 AM + Platemail total armor = 6.1667 + 10 = 16.1667",
        Fixed::from_ratio(1610, 100)..=Fixed::from_ratio(1625, 100),
    ));
    let m_base = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", am).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_base, am)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Baseline Dagon 400 vs 26.5% MR = 294",
            293..=295,
        ));

    // 1. Activate Metamorphic Mandible: 30s CD, +15% MS (362.25), -30% TOTAL armor (11.3167), +40% mult MR (176.4 dmg)!
    s.hero(foe).refresh_hero(true, true);
    s.hero(am)
        .use_item("item_metamorphic_mandible")
        .until_cast();
    s.observe(am)
        .item("item_metamorphic_mandible")
        .cooldown
        .assert_in(Interval::data(
            "Metamorphic Mandible 30s CD",
            29.5.s()..=30.0.s(),
        ));
    s.advance(500.ms());
    s.observe(am)
        .has_effect(Ef::METAMORPHIC_MANDIBLE)
        .assert_true();
    s.observe(am).move_speed.assert_in(Interval::data(
        "Mandible +15% MS (315 * 1.15 = 362.25)",
        Fixed::from_int(362)..=Fixed::from_int(363),
    ));
    s.observe(am).armor.assert_in(Interval::data(
        "Mandible -30% TOTAL armor (16.1667 * 0.7 = 11.3167, NOT only base 14.32)",
        Fixed::from_ratio(1120, 100)..=Fixed::from_ratio(1145, 100),
    ));
    let m_act = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", am).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_act, am)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Mandible +40% mult MR: 400 * 0.735 * 0.60 = 176.4",
            175..=178,
        ));

    // Multi-beat duration timeline: still active at +3.5s, expired past 5.0s (+5.4s)!
    s.advance(2.9.s());
    s.observe(am)
        .has_effect(Ef::METAMORPHIC_MANDIBLE)
        .assert_true();
    s.advance(1.9.s());
    s.observe(am)
        .has_effect(Ef::METAMORPHIC_MANDIBLE)
        .assert_false();
    s.observe(am).move_speed.assert_eq(Fixed::from_int(315));
    s.observe(am).armor.assert_in(Interval::data(
        "Armor restored to 16.1667 after Mandible expires",
        Fixed::from_ratio(1610, 100)..=Fixed::from_ratio(1625, 100),
    ));

    // 2. Basic dispel removes buff early!
    s.hero(am).refresh_hero(true, true);
    s.hero(am)
        .use_item("item_metamorphic_mandible")
        .until_cast();
    s.advance(200.ms());
    s.observe(am)
        .has_effect(Ef::METAMORPHIC_MANDIBLE)
        .assert_true();
    s.hero(am).dispel(false, true);
    s.advance(100.ms());
    s.observe(am)
        .has_effect(Ef::METAMORPHIC_MANDIBLE)
        .assert_false();
    s.observe(am).move_speed.assert_eq(Fixed::from_int(315));

    // 3. Mute blocks active; Silence allows active!
    s.hero(am).refresh_hero(true, true);
    s.hero(foe).control(am, ControlKind::Mute, 1.2.s());
    s.advance(100.ms());
    s.hero(am)
        .try_use_item("item_metamorphic_mandible")
        .allow_rejected();
    s.advance(100.ms());
    s.observe(am)
        .has_effect(Ef::METAMORPHIC_MANDIBLE)
        .assert_false();
    s.advance(1.2.s());

    s.hero(foe).control(am, ControlKind::Silence, 1.2.s());
    s.advance(100.ms());
    s.hero(am)
        .use_item("item_metamorphic_mandible")
        .until_cast();
    s.advance(100.ms());
    s.observe(am)
        .has_effect(Ef::METAMORPHIC_MANDIBLE)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Metamorphic Mandible total_armor_pct multiplies negative total armor instead of reducing positive armor only, causing armor gain under Slardar Corrosive Haze (live act armor=-15.6833; dotaoss -9.68333)"]
fn metamorphic_mandible_on_negative_armor_reduces_positive_armor_only() {
    // Live Dota 7029: Metamorphic Mandible's -30% armor reduces positive armor (base and positive
    // bonus armor), NEVER negative armor debuffs!
    // L1 Anti-Mage base armor = 6.1667:
    // - Positive control (bare AM): 6.1667 * 0.70 = 4.3167.
    // - Under Slardar R3 Corrosive Haze (-20 armor -> -13.8333):
    //   Live reduces base armor by 30% (6.1667 * -0.30 = -1.85) -> -15.6833 armor!
    //   dotaoss multiplies total armor -13.8333 * 0.70 = -9.6833 (GAINING +4.15 armor!).
    let (mut s, [am, slardar]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(1).at(ARENA_WEST).neutral(
            2,
            "item_metamorphic_mandible",
            Some(dotaoss_core::item_by_key("item_enhancement_brawny").unwrap()),
        ),
        Seat::dire(HeroId::SLARDAR)
            .level(18)
            .learn(Ab::CORROSIVE_HAZE, 3)
            .at(arena_east(400)),
    ])
    .passive()
    .build();

    // Control: bare positive-armor Anti-Mage drops from 6.1667 -> 4.3167 in BOTH engines!
    s.observe(am).armor.assert_in(Interval::data(
        "Bare L1 Anti-Mage armor = 6.1667",
        Fixed::from_ratio(614, 100)..=Fixed::from_ratio(620, 100),
    ));
    s.hero(am)
        .use_item("item_metamorphic_mandible")
        .until_cast();
    s.advance(200.ms());
    s.observe(am).armor.assert_in(Interval::data(
        "Positive-armor control: 6.1667 * 0.70 = 4.3167",
        Fixed::from_ratio(429, 100)..=Fixed::from_ratio(435, 100),
    ));

    // Dispel Mandible, refresh CD, apply Slardar R3 Corrosive Haze (-20 -> -13.8333 armor).
    s.hero(am).dispel(false, true).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(slardar).cast_on(Ab::CORROSIVE_HAZE, am).until_cast();
    s.advance(100.ms());
    s.observe(am).armor.assert_in(Interval::data(
        "L1 AM under Slardar -20 armor = -13.8333",
        Fixed::from_ratio(-1387, 100)..=Fixed::from_ratio(-1380, 100),
    ));

    // Activate Mandible on negative armor: live drops to -15.6833 (base 6.1667 * 0.7 - 20)!
    s.hero(am)
        .use_item("item_metamorphic_mandible")
        .until_cast();
    s.advance(200.ms());
    s.observe(am).armor.assert_in(Interval::data(
        "Mandible on -13.8333 armor: 6.1667 * 0.7 - 20 = -15.6833",
        Fixed::from_ratio(-1572, 100)..=Fixed::from_ratio(-1564, 100),
    ));
}
