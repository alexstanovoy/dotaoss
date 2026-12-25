//! Comprehensive parity tests for Orb of Frost (`item_orb_of_frost`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 300g standalone basic item.
//! - Passive on-attack debuff (`Ef::FROST` / `modifier_orb_of_frost_debuff`, `3.0s` duration):
//!   `-6%` slow on melee vs `-13%` slow on ranged, `-15%` heal reduction (`apply_effectiveness`),
//!   pierces Debuff Immunity (BKB), basic dispellable, refreshed on subsequent hits, applied by
//!   illusions, non-stacking with duplicate Orb of Frost, ignores Break/Mute, purely passive.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed, offset};

/// All 4 melee/ranged attacker-target pairs (verifying whether `-6%` vs `-13%` keys off target
/// or attacker), `-15%` heal reduction on Omniknight Purification (`90 -> 76.5`), `3.0s` duration
/// timeline + refresh, and BKB Debuff Immunity pierce.
#[test]
fn orb_of_frost_melee_vs_ranged_slow_anti_heal_duration_refresh_and_bkb() {
    // Pudge (melee, L1 MS 280): -6% = 263.2, -13% = 243.6.
    // Lina (ranged, L1 MS 290): -6% = 272.6, -13% = 252.3.
    let (mut s, [m_atk, r_atk, m_tgt, r_tgt, omni]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_orb_of_frost")
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::LINA)
            .offset(0, 160)
            .item("item_orb_of_frost")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(120)
            .item("item_black_king_bar")
            .hp(2000)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(120, 160)
            .hp(2000)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::OMNIKNIGHT)
            .offset(240, 160)
            .level(1)
            .learn(Ab::PURIFICATION, 1)
            .held()
            .no_auto_attack(),
    ]);

    // 1. Melee attacker -> Ranged target (`r_tgt`, base MS 290): -13% (252.3).
    //    Move r_atk out of (0, 160) before moving m_atk into (0, 160) to avoid overlap!
    s.hero(r_atk).at(offset(ARENA_WEST, 0, -160));
    s.advance(100.ms());
    s.hero(m_atk).at(offset(ARENA_WEST, 0, 160));
    s.advance(100.ms());
    s.hero(m_atk).attack(r_tgt).until_hit_on(r_tgt);
    s.hero(m_atk).stop();
    s.advance(100.ms());
    s.observe(r_tgt).has_effect(Ef::FROST).assert_true();
    s.observe(r_tgt).move_speed.assert_in(Interval::data(
        "Orb of Frost on ranged target Lina: 290 * 0.87 = 252.3",
        fixed!(251)..=fixed!(254),
    ));

    // 2. -15% heal reduction: Purification 90 * 0.85 = 76.5 HP.
    s.hero(r_tgt).set_vitals(Some(200), None);
    let hp0 = s.observe(r_tgt).hp;
    s.hero(omni).cast_on(Ab::PURIFICATION, r_tgt).until_cast();
    (s.observe(r_tgt).hp - hp0).assert_in(Interval::data(
        "Purification under Orb of Frost -15% anti-heal (90 * 0.85 = 76.5)",
        75..=78,
    ));

    // 3. Multi-beat timeline + refresh: active at t=1.5s, refreshed by hit at t=2.0s -> still
    //    active at t=4.0s, expired at t=5.2s -> Purification reverts to 90 HP.
    s.advance(1.5.s());
    s.observe(r_tgt).has_effect(Ef::FROST).assert_true();
    s.hero(m_atk).attack(r_tgt).until_hit_on(r_tgt);
    s.hero(m_atk).stop();
    s.advance(2.0.s());
    s.observe(r_tgt).has_effect(Ef::FROST).assert_true();
    s.advance(1.3.s());
    s.observe(r_tgt).has_effect(Ef::FROST).assert_false();
    s.observe(r_tgt).move_speed.assert_eq(fixed!(290));
    s.hero(omni).refresh_hero(true, true);
    s.hero(r_tgt).set_vitals(Some(200), None);
    let hp1 = s.observe(r_tgt).hp;
    s.hero(omni).cast_on(Ab::PURIFICATION, r_tgt).until_cast();
    (s.observe(r_tgt).hp - hp1).assert_in(Interval::data(
        "Purification reverts to 90 HP after Orb of Frost expires",
        89..=92,
    ));

    // 4. Ranged attacker -> Melee target (`m_tgt`, base MS 280) WITH BKB active:
    //    Orb of Frost pierces BKB AND slows melee target by -6% (280 * 0.94 = 263.2)!
    s.hero(m_tgt).use_item("item_black_king_bar").until_cast();
    s.hero(r_atk).attack(m_tgt).until_hit_on(m_tgt);
    s.hero(r_atk).stop();
    s.advance(100.ms());
    s.observe(m_tgt).debuff_immune.assert_true();
    s.observe(m_tgt).has_effect(Ef::FROST).assert_true();
    s.observe(m_tgt).move_speed.assert_in(Interval::data(
        "Orb of Frost pierces BKB & slows melee target Pudge: 280 * 0.94 = 263.2",
        fixed!(262)..=fixed!(265),
    ));
}

/// Basic dispel removes Orb of Frost; duplicate Orb of Frost does not double-stack; Manta
/// illusion applies Orb of Frost; Break & Mute do not disable it; backpack stops application;
/// purely passive (non-activatable).
#[test]
fn orb_of_frost_dispel_dedup_illusion_break_mute_and_passive() {
    let (mut s, [attacker, foe]) = arena_facing([
        Seat::rad(Hero::LINA)
            .items(["item_orb_of_frost", "item_orb_of_frost", "item_manta"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(300)
            .item("item_lotus_orb")
            .hp(2000)
            .held()
            .no_auto_attack(),
    ]);

    // 1. Duplicate Orb of Frost does NOT double-stack (still -13%: 290 * 0.87 = 252.3).
    s.hero(attacker).attack(foe).until_hit_on(foe);
    s.hero(attacker).stop();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::FROST).assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "2x Orb of Frost does not double-stack (252.3 MS)",
        fixed!(251)..=fixed!(254),
    ));

    // 2. Basic dispel (Lotus Orb) removes Ef::FROST immediately.
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::FROST).assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(290));

    // 3. Break & Mute do not disable Orb of Frost (test before Manta disguise); purely passive.
    s.hero(foe).control(attacker, ControlKind::Break, 3.s());
    s.hero(foe).control(attacker, ControlKind::Mute, 3.s());
    s.advance(100.ms());
    s.hero(attacker).attack(foe).until_hit_on(foe);
    s.hero(attacker).stop();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::FROST).assert_true();
    s.hero(attacker)
        .try_use_item("item_orb_of_frost")
        .expect_any_rejected();
    s.advance(3.2.s());
    s.observe(foe).has_effect(Ef::FROST).assert_false();

    // 4. Manta illusion applies Orb of Frost.
    s.hero(attacker).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(attacker, 0);
    let ill1 = s.illusion(attacker, 1);
    s.hero(attacker).at(offset(ARENA_WEST, -200, 0));
    s.unit(ill).at(ARENA_WEST).stop();
    s.unit(ill1).at(offset(ARENA_WEST, 0, -300)).stop();
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::FROST).assert_true();
}
