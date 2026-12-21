//! Void Spirit Astral Step (R) charges, dash, BKB-piercing slow & delayed pop, Basic dispel
//! immediate pop, L25R 140% crit, Desolator, no-cleave, Root lock, and True Strike scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn void_spirit_astral_step_dash_bkb_slow_pop_dispel_l25r_crit_no_cleave_and_root_lock() {
    // Build 7029 Astral Step:
    //   2 charges, restore = 25 / 20 / 15s (-3s L20L -> 12s), mana = 90, range = 200..1000,
    //   slow = 40 / 60 / 80% (pierces BKB -> 100 MS!), pop_delay = 1.25s,
    //   pop_damage = 130 / 230 / 330 Magical (~240 vs L1 Lion, ~96 reduced Magic through BKB!),
    //   Basic dispel pops Void Mark IMMEDIATELY once (0 pop later),
    //   instant attack applies Desolator & L25R 140% crit, does NOT cleave, Root disables!
    let (mut s, [vs, foe, bkb_foe, off_foe, cm]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(25)
            .learn(Ab::ASTRAL_STEP, 3)
            .talent(TalentSlot::of::<4>()) // L20L -3s Astral Step restore -> 12s
            .talent(TalentSlot::of::<7>()) // L25R 140% Astral Step crit
            .items(["item_desolator", "item_bfury", "item_refresher"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(550)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(320, -240) // outside 170u line radius, inside BFury cleave cone -> 0 dmg!
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(0, 220)
            .level(6)
            .learn(Ab::FROSTBITE, 1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Root disables Astral Step!
    s.hero(cm).cast_on(Ab::FROSTBITE, vs).until_cast();
    s.observe(vs).rooted.assert_true();
    s.hero(vs)
        .try_cast_on(Ab::ASTRAL_STEP, arena_east(800))
        .allow_rejected();
    s.observe(vs).pos.assert_eq(ARENA_WEST);
    s.wait_status_end(vs, StatusFlags::ROOTED);

    // 2. Dash through foe (300u) and BKB'd bkb_foe (550u) to east(800):
    //    - Desolator corruption applied to foe; NO Battle Fury cleave onto off_foe (0 dmg)!
    //    - 80% slow pierces BKB (bkb_foe MS -> 100!) and slows foe to 100 MS!
    //    - Basic dispel on foe pops Void Mark IMMEDIATELY (~240 Magical) with 0 later pop!
    //    - BKB'd bkb_foe takes reduced Magical pop (~96) after 1.25s!
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m_dash = s.checkpoint();
    s.hero(vs)
        .cast_on(Ab::ASTRAL_STEP, arena_east(800))
        .until_cast();
    s.observe(vs).pos.assert_within(
        arena_east(800),
        Interval::data("Astral Step lands at east(800)", fx(0)..=fx(16)),
    );
    s.observe(foe)
        .has_effect(Ef::ASTRAL_STEP_DEBUFF)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fx(100));
    s.observe(bkb_foe)
        .has_effect(Ef::ASTRAL_STEP_DEBUFF)
        .assert_true();
    s.observe(bkb_foe).move_speed.assert_eq(fx(100));
    // No cleave onto off_foe!
    s.observe_damage_since(m_dash, off_foe).assert_eq(0);
    // L25R 140% crit + Desolator + BFury instant attack hits foe hard (~436 physical before pop!).
    s.observe_damage_since(m_dash, foe)
        .assert_in(Interval::data(
            "L25R 140% crit + Desolator + BFury Astral Step instant attack",
            320..=520,
        ));

    // Basic dispel on foe immediately pops Void Mark (~240 Magical)!
    let m_disp = s.checkpoint();
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::ASTRAL_STEP_DEBUFF)
        .assert_false();
    s.observe_damage_since(m_disp, foe)
        .by_ability(Ab::ASTRAL_STEP)
        .assert_in(Interval::data(
            "Basic dispel immediately pops R3 Void Mark (~240)",
            232..=248,
        ));

    // Advance 1.4s past the 1.25s delay: foe takes 0 second pop; bkb_foe takes ~96 reduced Magic pop!
    let m_pop = s.checkpoint();
    s.advance(1.4.s());
    s.observe_damage_since(m_pop, foe)
        .by_ability(Ab::ASTRAL_STEP)
        .assert_eq(0);
    s.observe_damage_since(m_pop, bkb_foe)
        .by_ability(Ab::ASTRAL_STEP)
        .assert_in(Interval::data(
            "R3 Void Mark reduced Magic pop through BKB (~96)",
            88..=104,
        ));
}

#[test]
#[ignore = "pv3 RED: Astral Step instant attack lacks True Strike and misses Windrun 100% evasion (live Dota 7029 hits)"]
fn void_spirit_astral_step_has_true_strike_against_100pct_evasion() {
    // Live Dota 7029: Astral Step's instant attack cannot miss — dashing through Windrun (100% evasion)
    // lands the full physical attack (~88 dmg at L18) BEFORE the 1.25s delayed Magical pop.
    // DotaOSS (`systems/void_spirit.rs:368`) omits `true_strike: true, can_miss: false` and deals 0!
    let (mut s, [vs, foe, wr]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(18)
            .learn(Ab::ASTRAL_STEP, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(500)
            .level(15)
            .learn(Ab::WINDRUN, 4)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m = s.checkpoint();
    s.hero(vs)
        .cast_on(Ab::ASTRAL_STEP, arena_east(750))
        .until_cast();
    s.advance(200.ms()); // before 1.25s Magical pop!
    // Positive controls: Lion takes instant attack (~90..140) and Windrunner gets Void Mark.
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Astral Step instant attack hits stationary Lion",
        80..=150,
    ));
    s.observe(wr)
        .has_effect(Ef::ASTRAL_STEP_DEBUFF)
        .assert_true();
    // Live Dota 7029: Windrun 100% evasion is pierced by Astral Step True Strike (~70..115 dmg); DotaOSS deals 0!
    s.observe_damage_since(m, wr).assert_in(Interval::data(
        "Astral Step True Strike hits Windrun 100% evasion",
        60..=125,
    ));
}
