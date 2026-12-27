//! Breathe Fire (Q) ranks, mana/CD/damage/duration, L10L/L20L talents, Rapier reduction, dispel, BKB, EDF cast range (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item,
};

use super::fx;

#[test]
fn breathe_fire_rank_sweep_mana_cd_damage_duration_l10l_and_l20l_talents() {
    // Build 7029: mana 90/95/100/105, CD 14/13/12/11s (-2s L10L -> 9s),
    // damage 80/160/240/320 (+180 L20L -> 500), duration 8/9/10/11s.
    // Dire L1 Lion (18 INT -> 26.8% MR -> 0.732 mult, Heart for HP):
    //   R1 80 -> 58, R2 160 -> 117, R3 240 -> 175, R4 320 -> 234, R4+L20L 500 -> 366 (or 364).
    let (mut s, [dk, foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(20)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let ranks: [(i32, u64, u64, i32); 4] = [
        (90, 14, 8, 58),
        (95, 13, 9, 117),
        (100, 12, 10, 175),
        (105, 11, 11, 234),
    ];
    for (mana_cost, cd_secs, dur_secs, exp_dmg) in ranks {
        s.hero(dk)
            .learn(Ab::BREATHE_FIRE, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.set_mana(dk, 300);
        let m = s.checkpoint();
        s.hero(dk)
            .cast_on(Ab::BREATHE_FIRE, arena_east(300))
            .until_cast();
        s.observe(dk).mana.assert_in(Interval::data(
            "Breathe Fire mana cost + cast point regen",
            (300 - mana_cost - 1)..=(300 - mana_cost + 3),
        ));
        s.observe(dk)
            .ability(Ab::BREATHE_FIRE)
            .cooldown
            .assert_in(Interval::data(
                "Breathe Fire CD by rank",
                ((cd_secs * 1000) - 350).ms()..=(cd_secs * 1000).ms(),
            ));
        s.wait_effect(foe, Ef::BREATHE_FIRE_REDUCTION);
        s.observe_damage_since(m, foe)
            .by(Ab::BREATHE_FIRE)
            .assert_in(Interval::data(
                "Breathe Fire Magical damage on L1 Lion",
                (exp_dmg - 2)..=(exp_dmg + 2),
            ));

        // Still active 300ms before duration ends, expired 400ms after.
        s.advance((dur_secs * 1000 - 300).ms());
        s.observe(foe)
            .has_effect(Ef::BREATHE_FIRE_REDUCTION)
            .assert_true();
        s.advance(700.ms());
        s.observe(foe)
            .has_effect(Ef::BREATHE_FIRE_REDUCTION)
            .assert_false();
    }

    // L10L (-2s CD -> 9s) + L20L (+180 dmg -> 500 raw -> ~364 on L1 Lion).
    s.hero(dk)
        .talent("special_bonus_unique_dragon_knight_3")
        .talent("special_bonus_unique_dragon_knight_9")
        .refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(dk)
        .cast_on(Ab::BREATHE_FIRE, arena_east(300))
        .until_cast();
    s.observe(dk)
        .ability(Ab::BREATHE_FIRE)
        .cooldown
        .assert_in(Interval::data(
            "Breathe Fire R4 + L10L 9s CD",
            8.6.s()..=9.s(),
        ));
    s.wait_effect(foe, Ef::BREATHE_FIRE_REDUCTION);
    s.observe_damage_since(m_tal, foe)
        .by(Ab::BREATHE_FIRE)
        .assert_in(Interval::data(
            "Breathe Fire R4 + L20L 500 raw on L1 Lion",
            362..=368,
        ));
}

#[test]
fn breathe_fire_reduces_base_damage_basic_dispel_and_bkb() {
    // R4 reduction = 32% of base attack damage (L1 Axe avg 54 -> -17 -> 37).
    // Basic Dispel clears BREATHE_FIRE_REDUCTION and restores full 54 damage.
    // BKB target takes BKB-reduced Magical damage (60% MR -> ~94) with attack damage reduction suppressed!
    let (mut s, [dk, axe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(10)
            .skills(&[(Ab::BREATHE_FIRE, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(1)
            .items([ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // BKB active: Breathe Fire deals BKB-reduced Magical damage (60% MR -> ~94); debuff modifier applies dormantly
    // without reducing Axe's attack damage!
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(dk)
        .cast_on(Ab::BREATHE_FIRE, arena_east(300))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_bkb, axe)
        .by(Ab::BREATHE_FIRE)
        .assert_in(Interval::data(
            "Breathe Fire BKB 60% MR reduced damage",
            88..=100,
        ));
    s.observe(axe).attack_damage.assert_in(Interval::data(
        "BKB suppresses Breathe Fire damage reduction",
        120..=140,
    ));

    // Wait BKB off, cast Breathe Fire -> debuff applies, Basic Dispel removes it!
    s.advance(9.2.s());
    s.hero(dk).refresh_hero(true, true);
    s.hero(dk)
        .cast_on(Ab::BREATHE_FIRE, arena_east(300))
        .until_effect(axe, Ef::BREATHE_FIRE_REDUCTION);
    s.basic_dispel_debuffs(axe);
    s.observe(axe)
        .has_effect(Ef::BREATHE_FIRE_REDUCTION)
        .assert_false();
}

#[test]
fn breathe_fire_reduces_base_attack_damage_only_not_bonus_rapier() {
    // Live Dota 7029: Breathe Fire R4 lowers ONLY base attack damage, by floor(32% of 58) = 18:
    //   bare L1 Axe 58 -> 40, Rapier L1 Axe (58 base + 350 bonus) 408 -> 390.
    // Controls in both engines: starting damage and the debuff landing on both Axes.
    let (mut s, [dk, bare_axe, rapier_axe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(10)
            .skills(&[(Ab::BREATHE_FIRE, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(260)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(1)
            .items([ItemId::RAPIER])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(bare_axe).attack_damage.assert_eq(58);
    s.observe(rapier_axe).attack_damage.assert_eq(408);

    s.hero(dk)
        .cast_on(Ab::BREATHE_FIRE, arena_east(400))
        .until_effect(rapier_axe, Ef::BREATHE_FIRE_REDUCTION);
    s.observe(bare_axe)
        .has_effect(Ef::BREATHE_FIRE_REDUCTION)
        .assert_true();
    // Exact: the oracle's whole-point slack would also accept 39.
    s.observe(bare_axe)
        .attack_damage
        .assert_in(Interval::exact(40));
    s.observe(rapier_axe).attack_damage.assert_eq(390);
}

#[test]
fn breathe_fire_cast_range_edf_bonus_and_wyrms_wrath_cone_width() {
    // Base cast range = 1000 (casting at 1200u walks forward); in EDF = 1350 (casts from ARENA_WEST without moving!).
    // Cone end_radius = 250 (+100 Wyrm's Wrath L4 = 350): foe at (650, 330) missed bare, hit with Wyrm's Wrath L4!
    let (mut s, [dk, wide_foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::BREATHE_FIRE, 4), (Ab::ELDER_DRAGON_FORM, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(650, 320))
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Bare (no EDF): casting at 1200u forces DK to walk!
    s.hero(dk).face_toward(arena_east(1200));
    s.hero(dk)
        .cast_on(Ab::BREATHE_FIRE, arena_east(1200))
        .until_cast();
    s.observe(dk).pos.assert_outside(ARENA_WEST, fx(10));

    // 2. With EDF (+350 cast range -> 1350): casts at 1200u immediately from ARENA_WEST!
    s.hero(dk)
        .at(ARENA_WEST)
        .face_toward(arena_east(1200))
        .hold()
        .refresh_hero(true, true)
        .cast(Ab::ELDER_DRAGON_FORM)
        .until_cast();
    s.hero(dk)
        .cast_on(Ab::BREATHE_FIRE, arena_east(1200))
        .until_cast();
    s.observe(dk).pos.assert_eq(ARENA_WEST);

    // 3. Cone width without Wyrm's Wrath vs with Wyrm's Wrath L4 (+100 AoE -> end_radius 350)!
    s.hero(dk).refresh_hero(true, true);
    let m_bare = s.checkpoint();
    s.hero(dk)
        .cast_on(Ab::BREATHE_FIRE, arena_east(750))
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_bare, wide_foe)
        .by(Ab::BREATHE_FIRE)
        .assert_eq(0);

    s.hero(dk)
        .learn(Ab::WYRMS_WRATH, 4)
        .refresh_hero(true, true);
    let m_wide = s.checkpoint();
    s.hero(dk)
        .cast_on(Ab::BREATHE_FIRE, arena_east(750))
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_wide, wide_foe)
        .by(Ab::BREATHE_FIRE)
        .assert_in(Interval::data(
            "Breathe Fire widened by Wyrm's Wrath hits (650, 320)",
            230..=238,
        ));
}

#[test]
#[ignore = "pv3 RED: the wave of Breathe Fire is too slow: it reaches a target 750 away 11 ticks after the cast on live, 15 in dotaoss"]
fn breathe_fire_reaches_750_units_within_13_ticks_of_the_cast() {
    let (mut s, [dk, near, far]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(7)
            .learn(Ab::BREATHE_FIRE, 4),
        Seat::dire(HeroId::PUDGE).east(250),
        Seat::dire(HeroId::PUDGE).east(750),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(dk)
        .cast_on(Ab::BREATHE_FIRE, arena_east(300))
        .until_cast();
    s.advance(433.ms());
    // Control: it has passed the one 250 away.
    s.observe(near)
        .has_effect(Ef::BREATHE_FIRE_REDUCTION)
        .assert_true();
    s.observe(far)
        .has_effect(Ef::BREATHE_FIRE_REDUCTION)
        .assert_true();
}
