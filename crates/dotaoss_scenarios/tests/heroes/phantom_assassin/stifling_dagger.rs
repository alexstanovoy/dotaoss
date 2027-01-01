//! Phantom Assassin Stifling Dagger (Q) exact ranks, talents (L10L/L15L/L25L), evasion,
//! Ethereal, disjoint, Linken's, Lotus, and BKB dormancy (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn phantom_assassin_stifling_dagger_rank_sweep_exact_damage_slow_cd_l10l_l15l_dispel_and_sny() {
    // Build 7029 Stifling Dagger:
    //   mana = 30, CD = 6.0s (-2.5s with L10L -> 3.5s), cast range = 700 / 850 / 1000 / 1150,
    //   slow = -50% MS for 2.1 / 2.4 / 2.7 / 3.0s (Basic dispellable).
    //   base_damage = 65 / 70 / 75 / 80, attack_factor = 25 / 40 / 55 / 70% (+20% L15L -> 90%).
    // PA L15 + 2x Relic (+110 dmg): base 106..=108 + 110 = 216..=218 (avg 217).
    // Target: L1 Lion (armor 3.0 -> phys mult 100/118 = 0.84746, MS 290 -> -50% = 145).
    //   R1: (65 + 217*0.25) = 119.25 * 0.84746 = 101
    //   R2: (70 + 217*0.40) = 156.80 * 0.84746 = 133
    //   R3: (75 + 217*0.55) = 194.35 * 0.84746 = 165
    //   R4: (80 + 217*0.70) = 231.90 * 0.84746 = 197
    //   R4 + L15L (90%): (80 + 217*0.90) = 275.30 * 0.84746 = 233
    let (mut s, [pa, lion]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(15)
            .items(["item_relic", "item_relic"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items(["item_vitality_booster", "item_vitality_booster"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    for (expected_dmg, slow_still, slow_gone) in [
        (101, 1.85.s(), 2.25.s()),
        (133, 2.15.s(), 2.55.s()),
        (165, 2.45.s(), 2.85.s()),
        (197, 2.75.s(), 3.15.s()),
    ] {
        s.hero(pa)
            .learn(Ab::STIFLING_DAGGER, 1)
            .refresh_hero(true, true);
        s.hero(lion).dispel(false, false).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(pa)
            .cast_on(Ab::STIFLING_DAGGER, lion)
            .until_effect(lion, Ef::STIFLING_DAGGER_SLOW);
        s.observe(pa)
            .ability(Ab::STIFLING_DAGGER)
            .cooldown
            .assert_in(Interval::data(
                "Stifling Dagger 6.0s CD after flight",
                5.4.s()..=6.0.s(),
            ));
        s.observe_damage_since(m, lion).assert_in(Interval::data(
            "Stifling Dagger (base + 217*factor)*0.8475",
            (expected_dmg - 3)..=(expected_dmg + 3),
        ));
        s.observe(lion).move_speed.assert_eq(fx(145));
        s.advance(slow_still);
        s.observe(lion)
            .has_effect(Ef::STIFLING_DAGGER_SLOW)
            .assert_true();
        s.advance(slow_gone - slow_still);
        s.observe(lion)
            .has_effect(Ef::STIFLING_DAGGER_SLOW)
            .assert_false();
    }

    // L10L (-2.5s CD -> 3.5s) + L15L (+20% attack factor -> 90% = ~233 dmg).
    s.hero(pa)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.hero(lion).refresh_hero(true, true);
    let m15 = s.checkpoint();
    s.hero(pa).cast_on(Ab::STIFLING_DAGGER, lion).until_cast();
    s.observe(pa)
        .ability(Ab::STIFLING_DAGGER)
        .cooldown
        .assert_in(Interval::data(
            "L10L Stifling Dagger 3.5s CD",
            3.3.s()..=3.55.s(),
        ));
    s.wait_effect(lion, Ef::STIFLING_DAGGER_SLOW);
    s.observe_damage_since(m15, lion).assert_in(Interval::data(
        "R4 + L15L (80 + 217*0.90)*0.8475 = 233",
        230..=236,
    ));

    // Basic dispel removes Stifling Dagger slow immediately.
    s.hero(lion).dispel(false, false);
    s.observe(lion)
        .has_effect(Ef::STIFLING_DAGGER_SLOW)
        .assert_false();
    s.observe(lion).move_speed.assert_eq(fx(290));

    // SnY (20% status resist): 3.0s * 0.8 = 2.4s (active at 2.15s, gone at 2.60s).
    s.hero(lion).item(ItemId::SANGE_AND_YASHA);
    s.hero(pa).refresh_hero(true, true);
    s.hero(pa)
        .cast_on(Ab::STIFLING_DAGGER, lion)
        .until_effect(lion, Ef::STIFLING_DAGGER_SLOW);
    s.advance(2.15.s());
    s.observe(lion)
        .has_effect(Ef::STIFLING_DAGGER_SLOW)
        .assert_true();
    s.advance(0.45.s());
    s.observe(lion)
        .has_effect(Ef::STIFLING_DAGGER_SLOW)
        .assert_false();
}

#[test]
fn phantom_assassin_stifling_dagger_ethereal_disjoint_linkens_lotus_and_l25l_triple() {
    // - Ethereal (Ghost Scepter): 0 physical damage, slow STILL lands!
    // - Blink Dagger disjoints incoming Stifling Dagger (0 dmg, no slow).
    // - Lotus Orb reflects Stifling Dagger back onto PA (PA takes damage & slow).
    // - Primary Linken's blocks primary dagger while L25L Triple Strike secondary daggers still hit!
    let (mut s, [pa, wr, extra1, extra2]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(25)
            .learn(Ab::STIFLING_DAGGER, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(500)
            .level(15)
            .items(["item_ghost", "item_blink", "item_lotus_orb", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(400, 160)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(400, -160)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Ghost Scepter Ethereal: 0 physical damage, slow STILL lands!
    s.hero(wr).use_item("item_ghost").until_cast();
    let m_eth = s.checkpoint();
    s.hero(pa)
        .cast_on(Ab::STIFLING_DAGGER, wr)
        .until_effect(wr, Ef::STIFLING_DAGGER_SLOW);
    s.observe_damage_since(m_eth, wr).assert_eq(0);
    s.hero(wr).dispel(false, true).dispel(false, false);

    // 2. Blink Dagger disjoints incoming Stifling Dagger.
    s.hero(pa).refresh_hero(true, true);
    s.advance(100.ms());
    let m_disj = s.checkpoint();
    s.hero(pa).cast_on(Ab::STIFLING_DAGGER, wr).until_cast();
    s.advance(100.ms());
    s.hero(wr)
        .use_item_on("item_blink", arena_east(850))
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_disj, wr).assert_eq(0);
    s.observe(wr)
        .has_effect(Ef::STIFLING_DAGGER_SLOW)
        .assert_false();
    s.hero(wr).at(arena_east(400)).stop();

    // 3. Lotus Orb reflects Stifling Dagger onto PA.
    s.hero(pa).refresh_hero(true, true);
    s.hero(wr).use_item_on("item_lotus_orb", wr).until_cast();
    let m_lotus = s.checkpoint();
    s.hero(pa)
        .cast_on(Ab::STIFLING_DAGGER, wr)
        .until_effect(pa, Ef::STIFLING_DAGGER_SLOW);
    s.observe_damage_since(m_lotus, pa)
        .assert_in(Interval::data(
            "Reflected Stifling Dagger damages PA",
            40..=300,
        ));
    s.hero(wr).dispel(false, true).dispel(false, false);

    // 4. L25L Triple Strike + Linken's on primary: primary blocked, both secondary daggers land!
    s.hero(pa)
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(wr).item(ItemId::LINKENS_SPHERE);
    let m_tri = s.checkpoint();
    s.hero(pa)
        .cast_on(Ab::STIFLING_DAGGER, wr)
        .until_effect(extra1, Ef::STIFLING_DAGGER_SLOW);
    s.advance(300.ms());
    s.observe_damage_since(m_tri, wr).assert_eq(0);
    s.observe_damage_since(m_tri, extra1)
        .assert_in(Interval::data(
            "Secondary L25L dagger hits extra1",
            100..=300,
        ));
    s.observe_damage_since(m_tri, extra2)
        .assert_in(Interval::data(
            "Secondary L25L dagger hits extra2",
            100..=300,
        ));
}

#[test]
fn phantom_assassin_stifling_dagger_has_true_strike_against_100pct_evasion() {
    // Live Dota 7029: Stifling Dagger cannot miss against 100% evasion (Windrun), dealing full
    // physical damage (~125 on L15 Windranger with Heart) while PA's normal melee attack misses (0).
    let (mut s, [pa, wr]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(25)
            .learn(Ab::STIFLING_DAGGER, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(140)
            .level(15)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    // Positive control: PA's normal melee attack misses 100% Windrun evasion (0 damage).
    let m_atk = s.checkpoint();
    s.hero(pa).attack(wr).until_hit();
    s.hero(pa).stop();
    s.observe_damage_since(m_atk, wr).assert_eq(0);

    // Stifling Dagger has True Strike on live Dota 7029: hits through Windrun for ~125 physical dmg.
    let m_dag = s.checkpoint();
    s.hero(pa)
        .cast_on(Ab::STIFLING_DAGGER, wr)
        .until_effect(wr, Ef::STIFLING_DAGGER_SLOW);
    s.observe_damage_since(m_dag, wr).assert_in(Interval::data(
        "R4 Stifling Dagger hits through Windrun 100% evasion (~125 dmg)",
        118..=132,
    ));
}

#[test]
fn phantom_assassin_stifling_dagger_slow_applies_dormant_under_bkb() {
    // Live Dota 7029: Stifling Dagger physical damage pierces BKB, AND its slow modifier
    // (modifier_phantom_assassin_stiflingdagger) IS applied dormant under BKB (MS stays 290 while
    // Debuff Immune, has_effect == true).
    let (mut s, [pa, lion]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(15)
            .learn(Ab::STIFLING_DAGGER, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(lion).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.hero(pa).cast_on(Ab::STIFLING_DAGGER, lion).until_cast();
    s.advance(500.ms());
    // Positive controls: physical damage pierced BKB and MS stays 290 while BKB is active.
    s.observe_damage_since(m, lion).assert_in(Interval::data(
        "Stifling Dagger R4 physical damage pierces BKB",
        120..=150,
    ));
    s.observe(lion).move_speed.assert_eq(fx(290));
    // Slow debuff is present dormant under BKB on live Dota 7029.
    s.observe(lion)
        .has_effect(Ef::STIFLING_DAGGER_SLOW)
        .assert_true();
}

#[test]
fn stifling_dagger_slows_the_enemy_whose_aeon_disk_it_sets_off() {
    // The hit lands first: it sets the disk off, whose dispel comes before the slow, so the slow is on
    // him, shortened by the disk's status resistance.
    let (mut s, [pa, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(10)
            .learn(Ab::STIFLING_DAGGER, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(20)
            .item("item_aeon_disk")
            .held()
            .no_auto_attack(),
    ])
    .build();
    // The disk is ready 6 seconds after it is picked up, and goes off below 70% of 2250 health.
    s.advance(6.5.s());
    s.set_hp(foe, 1600);
    s.hero(pa)
        .cast_on(Ab::STIFLING_DAGGER, foe)
        .until_effect(foe, Ef::AEON_DISK_BUFF);
    s.advance(100.ms());
    // Control: the disk is shielding him.
    s.observe(foe).has_effect(Ef::AEON_DISK_BUFF).assert_true();
    // Half of Sven's 325.
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(325, 2));
}

#[test]
fn stifling_dagger_l25l_extra_daggers_widen_with_gleipnir() {
    // Live Dota 7029: R4 Stifling Dagger with L25L (+2 daggers) + Gleipnir hits secondary enemies
    // at 1195u (past bare 1150u cast range).
    let (mut s, [pa, primary, near_e, far_e]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(25)
            .learn(Ab::STIFLING_DAGGER, 4)
            .talent(TalentSlot::of::<6>()) // L25L +2 Stifling Daggers
            .item("item_gungir")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(900)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(1195)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(pa)
        .cast_on(Ab::STIFLING_DAGGER, primary)
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m, primary)
        .total()
        .assert_in(Interval::data("Primary dagger hits", 100..=500));
    s.observe_damage_since(m, near_e)
        .total()
        .assert_in(Interval::data(
            "Near L25L secondary dagger hits at 900u",
            100..=500,
        ));
    s.observe_damage_since(m, far_e)
        .total()
        .assert_in(Interval::data(
            "Far L25L secondary dagger with Gleipnir hits at 1195u",
            100..=500,
        ));
}

/// The two extra daggers fly at random visible enemies in reach. With three creeps and one hero to
/// choose from, twelve casts that all pick the hero are no chance: that would be 1 in 4096.
#[test]
#[ignore = "pv3 RED: the extra daggers always pick a hero first"]
fn stifling_dagger_l25l_extra_daggers_pick_enemies_at_random() {
    let (mut s, [assassin, target, hero]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(25)
            .learn(Ab::STIFLING_DAGGER, 4)
            .talent("special_bonus_unique_phantom_assassin"),
        Seat::dire(HeroId::PUDGE).east(400).level(25),
        Seat::dire(HeroId::CENTAUR).offset(700, 300).level(25),
    ])
    .passive()
    .build();
    for y in [-300, -150, 150] {
        s.spawn_demo_melee_creep(assassin, Team::Dire, arena_offset(300, y));
    }
    let mut spared = 0;
    for _ in 0..12 {
        s.hero(assassin).refresh_hero(true, true);
        for foe in [target, hero] {
            s.hero(foe).refresh_hero(true, true);
        }
        let mark = s.checkpoint();
        s.hero(assassin)
            .cast_on(Ab::STIFLING_DAGGER, target)
            .until_cast();
        s.advance(1200.ms());
        spared += i32::from(s.observe_damage_since(mark, hero).total().value() == 0);
    }
    assert!(spared > 0, "all twelve casts threw a dagger at the hero");
}

/// The damage of a dagger is the ability's, and is told so, for all that it carries an attack.
#[test]
#[ignore = "pv3 RED: the damage of Stifling Dagger is told as an attack's"]
fn stifling_dagger_damage_names_stifling_dagger() {
    let (mut s, [assassin, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(20)
            .learn(Ab::STIFLING_DAGGER, 4),
        Seat::dire(HeroId::PUDGE).east(500).level(20),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(assassin)
        .cast_on(Ab::STIFLING_DAGGER, foe)
        .until_cast();
    s.advance(700.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::STIFLING_DAGGER)
        .assert_gt(0);
}
