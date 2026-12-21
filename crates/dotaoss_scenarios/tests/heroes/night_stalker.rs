//! Night Stalker (`npc_dota_hero_night_stalker`) Dota 7.42a comprehensive scenario suite.
//!
//! Covers base stats L1–L30, Hunter in the Night (innate level, scaling, Scepter MS/AS & hero-kill
//! CD reset in Night/Day/Break, L15L night status resist, Break, backpack), Void (ranks 1–4, Day
//! vs Night duration & ministun, TP cancel, Kaya, Aether Lens, Basic dispel, Linken's/Lotus, Shard
//! AoE unit-only targeting & BKB, L10R), Crippling Fear (ranks 1–4, Day vs Night duration, 0.1s
//! DPS timeline, L10L/L20R, dispel, BKB dormant linger, linger DPS outside aura, stun/death
//! lifecycle), Midnight Feast (ranks 1–4 passive attack heal, L25R, Day vs Night, 60% creep heal,
//! Break, active devour Night-only targeting & HP/MP restore), Dark Ascension (ranks 1–3,
//! L15R/L25L, forced Night synergy, flying movement, dispel, death/Aegis persistence), and legacy
//! non-VScript checks (Ability Draft, vision_radius, reset_hero, item_aghanims_shard_roshan).

use std::time::Duration;

use dotaoss_core::{NeutralKind, rules};
use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DraftedKit, EffectId as Ef, Fixed, HeroId, Inflictor, SlotId,
    StatusFlags as Sf, TalentSlot, Team, UnitKind,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::{cast_dmg, pudge_kit, rad};

fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn night_stalker_base_stats_l1_to_l30_day_and_l20l_str() {
    // Base stats (Day): STR 23 + 3.0/lvl, AGI 18 + 2.2/lvl, INT 15 + 1.6/lvl;
    // base dmg 40..44 (avg 42 + STR), base HP 200 (+20/STR), base Mana 75 (+12/INT),
    // base armor 2.0 (+AGI/6), MS 295.
    // L1:  STR 23 -> HP 660,  INT 15 -> Mana 255, AGI 18   -> armor 5.0, avg dmg 65
    // L15: STR 65 -> HP 1500, INT 37 -> Mana 519, avg dmg 107
    // L20: STR 80 -> HP 1800, avg dmg 122; + L20L (+15 STR -> 95): HP 2100, avg dmg 137
    // L30 (with L20L): STR 125 -> HP 2700, INT 61 -> Mana 807, avg dmg 167
    let (mut s, [ns, _foe]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER).level(1),
        Seat::dire(HeroId::LINA).level(1).east(600),
    ])
    .day()
    .passive()
    .build();
    s.advance(100.ms());

    s.observe(ns).max_hp.assert_eq(660);
    s.observe(ns).max_mana.assert_eq(255);
    s.observe(ns).armor.assert_eq(fx(5));
    s.observe(ns).move_speed.assert_eq(fx(295));
    s.observe(ns).attack_damage.assert_eq(65);

    s.hero(ns).level(15);
    s.advance(100.ms());
    s.observe(ns).max_hp.assert_eq(1500);
    s.observe(ns).max_mana.assert_eq(519);
    s.observe(ns).move_speed.assert_eq(fx(295));
    s.observe(ns).attack_damage.assert_eq(107);

    s.hero(ns).level(20);
    s.advance(100.ms());
    s.observe(ns).max_hp.assert_eq(1800);
    s.observe(ns).attack_damage.assert_eq(122);

    // L20L (TalentSlot::of::<4>()): +15 STR -> +300 max HP, +15 damage.
    s.hero(ns)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>());
    s.advance(100.ms());
    s.observe(ns).max_hp.assert_eq(2100);
    s.observe(ns).attack_damage.assert_eq(137);

    s.hero(ns).level(30);
    s.advance(100.ms());
    s.observe(ns).max_hp.assert_eq(2700);
    s.observe(ns).max_mana.assert_eq(807);
    s.observe(ns).move_speed.assert_eq(fx(295));
    s.observe(ns).attack_damage.assert_eq(167);
}

#[test]
#[ignore = "pv3 RED: Night Stalker Hunter in the Night innate reports ability level 0 instead of 1 on wire"]
fn night_stalker_hunter_in_the_night_innate_level_is_1_at_spawn() {
    // In-test controls passing in both engines; live Dota 7029 reports innate level 1 vs dotaoss 0.
    let (mut s, [ns, _]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER).level(1),
        Seat::dire(HeroId::LINA).level(1).east(600),
    ])
    .day()
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(ns).max_hp.assert_eq(660);
    s.observe(ns).ability(Ab::VOID).level.assert_eq(0);
    s.observe(ns)
        .ability(Ab::HUNTER_IN_THE_NIGHT)
        .level
        .assert_eq(1);
}

#[test]
fn hunter_in_the_night_scaling_scepter_backpack_break_and_l15l_status_resist() {
    // Hunter in the Night (innate):
    //   Night MS%: 24% + 2% per 3 hero levels (L1: 24% -> 365.8, L6: 28% -> 377.6,
    //              L15: 34% -> 395.3, L30: 44% -> 424.8).
    //   Scepter:   +15% night MS (L1: 295*1.39 = 410.05), +70 night AS (removed on backpack).
    //   Break:     suppresses night MS back to 295.0.
    //   L15L (TalentSlot::of::<2>()): +20% status resistance at Night ONLY (Scythe of Vyse 2.8s Hex ->
    //                         2.24s at Night, full 2.80s in Day).
    let (mut s, [ns, foe]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER).level(1),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(300)
            .items(["item_sheepstick", "item_energy_booster"]),
    ])
    .day()
    .passive()
    .build();
    s.advance(100.ms());

    // Daytime baseline: 295 MS.
    s.observe(ns).move_speed.assert_eq(fx(295));

    // Night L1: +24% MS = 365.8.
    s.time_of_day(true);
    s.advance(100.ms());
    s.observe(ns)
        .move_speed
        .assert_ratio(3658, 10, "L1 Night Hunter MS = 295 * 1.24");

    // Break suppresses Hunter in the Night MS back to 295.0.
    s.hero(foe).control(ns, ControlKind::Break, 2.s());
    s.advance(100.ms());
    s.observe(ns).move_speed.assert_eq(fx(295));
    s.wait_status_end(ns, Sf::BROKEN);
    s.advance(100.ms());
    s.observe(ns)
        .move_speed
        .assert_ratio(3658, 10, "Hunter MS restores after Break");

    // Scepter at Night L1: +15% MS (295 * 1.39 = 410.05); backpacking Scepter drops back to 365.8.
    s.hero(ns).item("item_ultimate_scepter");
    s.advance(100.ms());
    s.observe(ns)
        .move_speed
        .assert_ratio(41005, 100, "Scepter L1 Night MS = 295 * 1.39");
    s.hero(ns).backpack("item_ultimate_scepter", 0);
    s.advance(100.ms());
    s.observe(ns)
        .move_speed
        .assert_ratio(3658, 10, "Backpacked Scepter drops bonus night MS");

    // Level scaling: L6 (+28% -> 377.6), L15 (+34% -> 395.3), L30 (+44% -> 424.8).
    s.hero(ns).level(6);
    s.advance(100.ms());
    s.observe(ns)
        .move_speed
        .assert_ratio(3776, 10, "L6 Night Hunter MS = 295 * 1.28");

    s.hero(ns).level(15);
    s.advance(100.ms());
    s.observe(ns)
        .move_speed
        .assert_ratio(3953, 10, "L15 Night Hunter MS = 295 * 1.34");

    // L15L (+20% Night status resistance): Scythe of Vyse 2.8s Hex -> 2.24s at Night!
    s.hero(ns)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_sheepstick", ns).until_cast();
    s.advance(1.9.s());
    s.observe(ns).hexed.assert_true();
    s.advance(0.6.s());
    s.observe(ns).hexed.assert_false();

    // Same 2.8s Hex in Daytime lasts the full 2.8s (still hexed at t=2.5s, gone at t=3.1s).
    s.time_of_day(false);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(ns).move_speed.assert_eq(fx(295));
    s.hero(foe).use_item_on("item_sheepstick", ns).until_cast();
    s.advance(2.5.s());
    s.observe(ns).hexed.assert_true();
    s.advance(0.6.s());
    s.observe(ns).hexed.assert_false();

    // Back to Night at L30: +44% MS -> 424.8.
    s.time_of_day(true);
    s.hero(ns).level(30);
    s.advance(100.ms());
    s.observe(ns)
        .move_speed
        .assert_ratio(4248, 10, "L30 Night Hunter MS = 295 * 1.44");
}

#[test]
fn hunter_in_the_night_scepter_hero_kill_resets_basic_cds_at_night() {
    // Scepter Hunter in the Night resets basic ability cooldowns (NOT Dark Ascension) on hero kill.
    let (mut s, [ns, foe]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(18)
            .skills(&[
                (Ab::VOID, 4),
                (Ab::CRIPPLING_FEAR, 4),
                (Ab::DARK_ASCENSION, 3),
            ])
            .items(["item_ultimate_scepter", "item_dagon_5"]),
        Seat::dire(HeroId::LINA).level(1).east(250),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(ns).cast(Ab::DARK_ASCENSION).until_cast();
    s.hero(ns).cast_on(Ab::VOID, foe).until_cast();
    s.hero(ns).cast(Ab::CRIPPLING_FEAR).until_cast();
    s.advance(100.ms());
    s.observe(ns)
        .ability(Ab::VOID)
        .cooldown
        .assert_in(Interval::data(
            "Void on CD before kill",
            6500.ms()..=8000.ms(),
        ));
    s.observe(ns)
        .ability(Ab::CRIPPLING_FEAR)
        .cooldown
        .assert_in(Interval::data(
            "Crippling Fear on CD before kill",
            13.s()..=15.s(),
        ));

    s.hero(ns).use_item_on("item_dagon_5", foe).until_hit();
    s.wait_death(foe);
    s.advance(100.ms());
    s.observe(ns)
        .ability(Ab::VOID)
        .cooldown
        .assert_in(Interval::data(
            "Night kill resets Void CD",
            Duration::ZERO..=100.ms(),
        ));
    s.observe(ns)
        .ability(Ab::CRIPPLING_FEAR)
        .cooldown
        .assert_in(Interval::data(
            "Night kill resets Crippling Fear CD",
            Duration::ZERO..=100.ms(),
        ));
    s.observe(ns)
        .ability(Ab::DARK_ASCENSION)
        .cooldown
        .assert_in(Interval::data("Ult CD NOT reset", 120.s()..=132.s()));
}

#[test]
fn hunter_in_the_night_scepter_hero_kill_day_and_break_probe() {
    // Probe Scepter Hunter in the Night basic CD reset during Daytime (without Dark Ascension)
    // and during Nighttime while Broken!
    let (mut s, [ns, foe_day, foe_brk]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(18)
            .skills(&[(Ab::VOID, 4), (Ab::CRIPPLING_FEAR, 4)])
            .items(["item_ultimate_scepter", "item_dagon_5"]),
        Seat::dire(HeroId::LINA).level(1).east(250),
        Seat::dire(HeroId::LINA).level(1).offset(250, 180),
    ])
    .day()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Daytime kill: probe whether Scepter CD reset fires during Daytime!
    s.hero(ns).cast_on(Ab::VOID, foe_day).until_cast();
    s.hero(ns).cast(Ab::CRIPPLING_FEAR).until_cast();
    s.advance(100.ms());
    s.hero(ns).use_item_on("item_dagon_5", foe_day).until_hit();
    s.wait_death(foe_day);
    s.advance(100.ms());
    s.observe(ns)
        .ability(Ab::VOID)
        .cooldown
        .assert_in(Interval::data(
            "Day kill probe: does Scepter reset Void CD?",
            Duration::ZERO..=100.ms(),
        ));

    // 2. Nighttime kill while Broken: probe whether Break blocks Scepter CD reset!
    s.time_of_day(true);
    s.hero(ns).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ns).cast_on(Ab::VOID, foe_brk).until_cast();
    s.hero(ns).cast(Ab::CRIPPLING_FEAR).until_cast();
    s.hero(foe_brk).control(ns, ControlKind::Break, 4.s());
    s.advance(100.ms());
    s.hero(ns).use_item_on("item_dagon_5", foe_brk).until_hit();
    s.wait_death(foe_brk);
    s.advance(100.ms());
    s.observe(ns)
        .ability(Ab::VOID)
        .cooldown
        .assert_in(Interval::data(
            "Broken Night kill probe: does Scepter reset Void CD?",
            6000.ms()..=8000.ms(),
        ));
}

#[test]
fn void_ranks_day_vs_night_damage_slow_ministun_tp_cancel_kaya_aether_and_l10r() {
    // Void: damage 80/160/240/320 Magical, mana 90/95/100/105, CD 11/10/9/8s (-1s L10R -> 7s),
    // range 525 (+200 Aether Lens -> 725), slow -50% MS / -50 AS, Basic dispellable.
    // Day: 1.25s duration, NO ministun (does NOT cancel TP Scroll!).
    // Night: 1.6/2.2/2.8/3.4s duration, 0.1s ministun (DOES cancel TP Scroll!).
    // L10 NS + 2x Energy Booster: INT 15 + 9*1.6 = 29.4 -> 29 -> max_mana = 75 + 29*12 + 500 = 923.
    // L1 Lina (0.285 MR -> 0.715 mult, 290 MS):
    //   R1: 80*0.715 = 57, R2: 114, R3: 172, R4: 229; R4 + Kaya (+6%): 243.
    let (mut s, [ns, foe]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(10)
            .items(["item_energy_booster", "item_energy_booster"]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(300)
            .items(["item_vitality_booster", "item_tpscroll"]),
    ])
    .day()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Ranks 1..4 Daytime damage, mana (923 - 90/95/100/105), CD, -50% MS slow (145), NO stun!
    let ranks: [(i32, i32, u64); 4] = [
        (57, 923 - 90, 11_000),
        (114, 923 - 95, 10_000),
        (172, 923 - 100, 9_000),
        (229, 923 - 105, 8_000),
    ];
    for (exp_dmg, exp_mana_left, exp_cd_ms) in ranks {
        s.hero(ns).learn(Ab::VOID, 1).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());
        let mk = s.checkpoint();
        s.hero(ns).cast_on(Ab::VOID, foe).until_cast();
        s.observe_damage_since(mk, foe).assert_in(Interval::data(
            "Void rank damage",
            (exp_dmg - 2)..=(exp_dmg + 2),
        ));
        s.observe(ns).mana.assert_in(Interval::data(
            "Void rank remaining mana after cast",
            (exp_mana_left - 3)..=(exp_mana_left + 3),
        ));
        s.observe(ns)
            .ability(Ab::VOID)
            .cooldown
            .assert_in(Interval::data(
                "Void rank CD",
                Duration::from_millis(exp_cd_ms - 300)..=Duration::from_millis(exp_cd_ms + 100),
            ));
        s.observe(foe)
            .has_effect(Ef::NIGHT_STALKER_VOID)
            .assert_true();
        s.observe(foe).move_speed.assert_eq(fx(145));
        s.observe(foe).stunned.assert_false();
    }

    // 2. Day duration 1.25s (active at 1.0s, expired at 1.5s) & Basic dispel removes Void.
    s.advance(1.0.s());
    s.observe(foe)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_true();
    s.advance(0.5.s());
    s.observe(foe)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(290));

    s.hero(ns)
        .refresh_hero(true, true)
        .cast_on(Ab::VOID, foe)
        .until_cast();
    s.observe(foe)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_true();
    s.dispel(foe, false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(290));

    // 3. Daytime Void does NOT interrupt enemy TP Scroll channel!
    s.hero(ns).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_tpscroll", arena_east(1200));
    s.advance(0.5.s());
    s.hero(ns).cast_on(Ab::VOID, foe).until_cast();
    s.advance(0.3.s());
    s.observe(foe).stunned.assert_false();
    s.hero(foe).stop();
    s.advance(100.ms());

    // 4. Nighttime R4 Void: 0.1s ministun cancels TP Scroll, 3.4s slow duration!
    s.time_of_day(true);
    s.hero(ns).refresh_hero(true, true);
    s.hero(foe).item("item_tpscroll").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_tpscroll", arena_east(1200));
    s.advance(0.4.s());
    s.hero(ns).cast_on(Ab::VOID, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_true();
    s.observe(foe).stunned.assert_true();
    s.advance(0.25.s());
    s.observe(foe).stunned.assert_false();
    s.advance(2.85.s());
    s.observe(foe).pos.assert_within(
        arena_east(300),
        Interval::data("Night Void ministun cancelled TP Scroll", fx(0)..=fx(30)),
    );
    s.observe(foe)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_true();
    s.advance(0.5.s());
    s.observe(foe)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_false();

    // 5. L10R (-1s CD -> 7s), Kaya (+6% spell amp -> 243 dmg), Aether Lens (+200 range -> 680u!).
    s.hero(ns)
        .talent(TalentSlot::of::<1>())
        .item("item_kaya")
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(680))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let mk_kaya = s.checkpoint();
    s.hero(ns).cast_on(Ab::VOID, foe).until_cast();
    s.observe_damage_since(mk_kaya, foe)
        .assert_in(Interval::data("R4 Void + Kaya (+6% = 243)", 240..=246));
    s.observe(ns)
        .ability(Ab::VOID)
        .cooldown
        .assert_in(Interval::data("L10R Void CD = 7.0s", 6700.ms()..=7100.ms()));
}

#[test]
fn void_linkens_lotus_bkb_and_shard_aoe_unit_only_targeting() {
    // Single-target Void: blocked by Linken's Sphere, reflected by Lotus Orb (with Night ministun).
    // Shard Void (400 AoE): unit-targeted ONLY (ground-target rejected), hits primary + secondary
    // enemy in 400u, hits BKB enemy for 40% Magical dmg (no slow/stun), does NOT trigger Lotus!
    // Melee Sven targets (150u range < 300u, 0.27 MR -> 0.73 mult, 325 MS):
    //   R4 Void: 320 * 0.73 = 234; BKB 40%: 320 * 0.73 * 0.4 = 93.4 (~93).
    let (mut s, [ns, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(10)
            .learn(Ab::VOID, 4)
            .item("item_energy_booster"),
        Seat::dire(HeroId::SVEN).level(1).east(300).items([
            "item_sphere",
            "item_lotus_orb",
            "item_black_king_bar",
            "item_vitality_booster",
        ]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(300, 200)
            .item("item_vitality_booster"),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Linken's Sphere blocks single-target Void (0 dmg, no debuff).
    let mk_link = s.checkpoint();
    s.hero(ns).cast_on(Ab::VOID, foe1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mk_link, foe1).assert_eq(0);
    s.observe(foe1)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_false();

    // 2. Lotus Orb reflects single-target Void onto Night Stalker (applies slow & ministun).
    s.hero(foe1).backpack("item_sphere", 0);
    s.hero(ns).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe1)
        .use_item_on("item_lotus_orb", foe1)
        .until_cast();
    let mk_ns = s.checkpoint();
    s.hero(ns).cast_on(Ab::VOID, foe1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mk_ns, ns).assert_in(Interval::data(
        "Reflected R4 Void dmg on NS (~231)",
        220..=245,
    ));
    s.observe(ns)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_true();
    s.wait_effect_end(ns, Ef::NIGHT_STALKER_VOID);
    s.wait_effect_end(foe1, Ef::NIGHT_STALKER_VOID);

    // 3. Shard AoE Void: ground-target rejected (unit-targeted only in Dota 7.42a build 7029).
    s.hero(ns).shard().refresh_hero(true, true);
    s.hero(foe1).refresh_hero(true, true);
    s.hero(foe2).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_gnd = s.checkpoint();
    s.hero(ns)
        .try_cast_on(Ab::VOID, arena_east(250))
        .allow_rejected();
    s.advance(400.ms());
    s.observe_damage_since(mk_gnd, foe1).assert_eq(0);
    s.observe(foe1)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_false();

    // 4. Unit-targeted Shard AoE Void on BKB foe1: hits foe1 (40% Magical, no slow/stun)
    //    AND foe2 (200u away <= 400u)!
    s.hero(foe1).use_item("item_black_king_bar").until_cast();
    let mk_bkb1 = s.checkpoint();
    let mk_aoe2 = s.checkpoint();
    s.hero(ns).cast_on(Ab::VOID, foe1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mk_bkb1, foe1)
        .assert_in(Interval::data(
            "Shard AoE Void vs BKB 40% Magical (~93)",
            88..=99,
        ));
    s.observe(foe1).stunned.assert_false();
    s.observe(foe1).move_speed.assert_eq(fx(325));
    s.observe_damage_since(mk_aoe2, foe2)
        .assert_in(Interval::data(
            "Shard AoE Void hits secondary enemy at 200u (~234)",
            228..=240,
        ));
    s.observe(foe2)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Aghanim's Shard unit-targeted Void triggers Lotus Orb reflection in live Dota 7029 (229 dmg + Void debuff on NS), whereas dotaoss skips Lotus reflection (0 dmg, false)"]
fn void_shard_unit_target_triggers_lotus_orb_reflection() {
    // Live Dota 7029: Aghanim's Shard Void remains unit-targeted with a 400 AoE around the target,
    // so casting it onto a Lotus-Orbed enemy DOES reflect Void back onto Night Stalker (229 dmg +
    // modifier_night_stalker_void). dotaoss skips Lotus reflection when Shard is owned (0 dmg)!
    let (mut s, [ns, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(10)
            .learn(Ab::VOID, 4)
            .shard()
            .item("item_energy_booster"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .items(["item_lotus_orb", "item_vitality_booster"]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(300, 200)
            .item("item_vitality_booster"),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(foe1)
        .use_item_on("item_lotus_orb", foe1)
        .until_cast();
    let mk_aoe2 = s.checkpoint();
    let mk_ns = s.checkpoint();
    s.hero(ns).cast_on(Ab::VOID, foe1).until_cast();
    s.advance(100.ms());

    // In-test control passing in both engines: Shard AoE still splashes secondary foe2 (200u away).
    s.observe_damage_since(mk_aoe2, foe2)
        .assert_in(Interval::data(
            "Control: Shard AoE Void hits secondary enemy at 200u (234)",
            234..=234,
        ));
    // Live Dota 7029 reflects Shard Void onto NS (229 dmg + debuff); dotaoss deals 0 & false!
    s.observe_damage_since(mk_ns, ns).assert_in(Interval::data(
        "Shard unit-targeted Void triggers Lotus Orb reflection (229 vs dotaoss 0)",
        229..=229,
    ));
    s.observe(ns)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Linken's Sphere blocks the unit-targeted Aghanim's Shard Void on its primary in live Dota 7029 (0 dmg, no debuff, Sphere on cooldown) while the 400 AoE still hits neighbours, whereas dotaoss's AoE path skips the spell block (227 dmg + debuff on the primary, Sphere ready)"]
fn void_shard_linkens_sphere_blocks_primary_but_aoe_still_hits_neighbours() {
    // R4 Void at Night on L1 Sven (MR 27%): 320 * 0.73 = 233.6 -> 234 per enemy.
    let (mut s, [ns, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(10)
            .learn(Ab::VOID, 4)
            .shard()
            .item("item_energy_booster"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .items(["item_sphere", "item_vitality_booster"]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(300, 200)
            .item("item_vitality_booster"),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());
    let m1 = s.checkpoint();
    let m2 = s.checkpoint();
    s.hero(ns).cast_on(Ab::VOID, foe1).until_cast();
    s.advance(100.ms());
    // In-test control passing in both engines: the AoE neighbour 200u away is hit.
    s.observe_damage_since(m2, foe2).assert_eq(234);
    s.observe(foe2)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_true();
    // Live Dota 7029: Linken's Sphere blocks the primary and goes on cooldown.
    s.observe_damage_since(m1, foe1).assert_eq(0);
    s.observe(foe1)
        .has_effect(Ef::NIGHT_STALKER_VOID)
        .assert_false();
    s.observe(foe1)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere 14s cooldown started by the block 0.1s before",
            13.8.s()..=13.95.s(),
        ));
}

#[test]
fn crippling_fear_ranks_day_vs_night_timeline_dps_radius_talents_and_dispel() {
    // Crippling Fear: mana 50, CD 30/25/20/15s, Day 3.0s, Night 4.5/5.0/5.5/6.0s,
    // radius 350 (+75 L20R -> 425), DPS 25/30/35/40 (+15 L10L -> 55), tick_rate 0.1s, undispellable.
    // L20 NS + Energy Booster: INT 15 + 19*1.6 = 45.4 -> 45 -> max_mana = 75 + 45*12 + 250 = 865.
    // L1 Lina (0.285 MR -> 0.715 mult):
    //   R4 (40 DPS) over 1.0s = 28.6; over full 3.0s Day = 85.8.
    //   R4 + L10L (55 DPS) over 1.0s = 39.3.
    let (mut s, [ns, foe_in, foe_edge]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(20)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(200)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(400)
            .item("item_vitality_booster"),
    ])
    .day()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Ranks 1..4 CD (30/25/20/15s) and mana cost (865 - 50 = 815).
    for exp_cd_ms in [30_000u64, 25_000, 20_000, 15_000] {
        s.hero(ns)
            .learn(Ab::CRIPPLING_FEAR, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(ns).cast(Ab::CRIPPLING_FEAR).until_cast();
        s.observe(ns).mana.assert_in(Interval::data(
            "Crippling Fear mana left (865-50)",
            812..=818,
        ));
        s.observe(ns)
            .ability(Ab::CRIPPLING_FEAR)
            .cooldown
            .assert_in(Interval::data(
                "Crippling Fear rank CD",
                Duration::from_millis(exp_cd_ms - 300)..=Duration::from_millis(exp_cd_ms + 100),
            ));
        s.advance(3.6.s());
    }

    // 2. Full 3.0s Daytime timeline at R4 (t=0.05s, t=1.05s, t=3.2s end) + foe at 400u out of 350u!
    s.hero(ns).refresh_hero(true, true);
    s.hero(foe_in).refresh_hero(true, true);
    s.hero(foe_edge).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_day = s.checkpoint();
    s.hero(ns).cast(Ab::CRIPPLING_FEAR).until_cast();
    s.advance(50.ms());
    s.observe(ns)
        .has_effect(Ef::CRIPPLING_FEAR_AURA)
        .assert_true();
    s.observe(foe_in).silenced.assert_true();
    s.observe(foe_edge).silenced.assert_false();

    s.advance(1.0.s());
    s.observe_damage_since(mk_day, foe_in)
        .assert_in(Interval::data("R4 Crippling Fear 1.05s dmg (~29)", 25..=33));
    // Strong dispel does NOT remove Crippling Fear aura from NS.
    s.dispel(ns, true, true);
    s.advance(100.ms());
    s.observe(ns)
        .has_effect(Ef::CRIPPLING_FEAR_AURA)
        .assert_true();

    // Check inside-aura total at t=2.85s (before aura expires & 0.5s linger diverges).
    s.advance(1.7.s());
    s.observe(ns)
        .has_effect(Ef::CRIPPLING_FEAR_AURA)
        .assert_true();
    s.observe_damage_since(mk_day, foe_in)
        .assert_in(Interval::data(
            "R4 Crippling Fear 2.85s inside-aura total (~80)",
            74..=88,
        ));
    s.advance(0.4.s());
    s.observe(ns)
        .has_effect(Ef::CRIPPLING_FEAR_AURA)
        .assert_false();
    s.observe_damage_since(mk_day, foe_edge).assert_eq(0);

    // 3. Nighttime duration (6.0s at R4) + L10L (+15 DPS -> 55 DPS) + L20R (+75 radius -> 425u hits 400u!).
    s.time_of_day(true);
    s.hero(ns)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(foe_in).refresh_hero(true, true);
    s.hero(foe_edge).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_tal = s.checkpoint();
    s.hero(ns).cast(Ab::CRIPPLING_FEAR).until_cast();
    s.advance(1.05.s());
    s.observe(foe_edge).silenced.assert_true();
    s.observe_damage_since(mk_tal, foe_edge)
        .assert_in(Interval::data(
            "L10L+L20R 55 DPS hits 400u (~39 over 1.05s)",
            34..=45,
        ));
    s.advance(4.45.s());
    s.observe(ns)
        .has_effect(Ef::CRIPPLING_FEAR_AURA)
        .assert_true();
    s.advance(1.1.s());
    s.observe(ns)
        .has_effect(Ef::CRIPPLING_FEAR_AURA)
        .assert_false();
}

#[test]
fn crippling_fear_bkb_dormant_linger_stun_persistence_and_death_cleanup() {
    // Real BKB blocks silence while reducing Crippling Fear DPS by 60% MR (~11.4 over 1.0s).
    // Dormant silence lingers (0.5s) and activates outside the aura once debuff immunity expires.
    // Caster stunned keeps aura active; caster death terminates the aura.
    let (mut s, [ns, foe]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(10)
            .learn(Ab::CRIPPLING_FEAR, 4),
        Seat::dire(HeroId::LINA).level(1).east(200).items([
            "item_black_king_bar",
            "item_vitality_booster",
            "item_dagon_5",
        ]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Real BKB blocks silence and reduces R4 Crippling Fear DPS (2 per 0.1s pulse = 20 over 1.0s
    //    in both live Dota 7029 and dotaoss).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mk_bkb = s.checkpoint();
    s.hero(ns).cast(Ab::CRIPPLING_FEAR).until_cast();
    s.advance(1.0.s());
    s.observe(foe).has_effect(Ef::CRIPPLING_FEAR).assert_true();
    s.observe(foe).silenced.assert_false();
    s.observe_damage_since(mk_bkb, foe)
        .assert_in(Interval::data(
            "Real BKB Crippling Fear DPS over 1.0s (20)",
            17..=23,
        ));
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.wait_effect_end(ns, Ef::CRIPPLING_FEAR_AURA);

    // 2. Dormant silence lingers and resumes outside aura once debuff immunity expires!
    s.hero(ns).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).spell_immune(0.6.s());
    s.hero(ns).cast(Ab::CRIPPLING_FEAR).until_cast();
    s.advance(0.4.s());
    s.observe(foe).has_effect(Ef::CRIPPLING_FEAR).assert_true();
    s.observe(foe).silenced.assert_false();
    s.hero(foe).at(arena_east(1000)).hold();
    s.advance(0.35.s());
    s.observe(foe).silenced.assert_true();
    s.advance(0.6.s());
    s.observe(foe).silenced.assert_false();

    // 3. Stun on NS does NOT stop Crippling Fear aura; killing NS DOES stop it!
    s.hero(foe)
        .at(arena_east(200))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).control(ns, ControlKind::Stun, 1.5.s());
    let mk_stun = s.checkpoint();
    s.advance(1.0.s());
    s.observe(ns)
        .has_effect(Ef::CRIPPLING_FEAR_AURA)
        .assert_true();
    s.observe(foe).silenced.assert_true();
    s.observe_damage_since(mk_stun, foe)
        .assert_in(Interval::data(
            "Aura keeps dealing DPS while NS stunned (~28)",
            23..=33,
        ));

    s.set_hp(ns, 100);
    s.hero(foe).use_item_on("item_dagon_5", ns).until_hit();
    s.wait_death(ns);
    s.advance(0.7.s());
    s.observe(foe).silenced.assert_false();
}

#[test]
#[ignore = "pv3 RED: Crippling Fear 0.5s debuff linger continues dealing DPS after leaving aura in live Dota 7029 (12 dmg = 4 ticks of 3), whereas dotaoss stops DPS outside radius (0 dmg)"]
fn crippling_fear_linger_continues_dealing_dps_outside_aura() {
    // Live Dota 7029: Crippling Fear's debuff modifier itself ticks Magical DPS (40 DPS at R4),
    // so after stepping outside the 350u aura the 0.5s linger keeps ticking (live logs 12 = 4 ticks of 3).
    // dotaoss (`night_stalker.rs:268`) ticks DPS only on units currently inside radius -> 0 dmg!
    let (mut s, [ns, foe]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(10)
            .learn(Ab::CRIPPLING_FEAR, 4),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(200)
            .item("item_vitality_booster"),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // In-test control passing in both engines: foe inside aura takes DPS and is silenced.
    let mk_in = s.checkpoint();
    s.hero(ns).cast(Ab::CRIPPLING_FEAR).until_cast();
    s.advance(0.45.s());
    s.observe(foe).silenced.assert_true();
    // R4 40 DPS ticks every 0.1s: 4 * 0.75 (Lina MR 25%) = 3 per tick.
    s.observe_damage_since(mk_in, foe).assert_in(Interval::data(
        "Control: 0.45s inside aura = 4..=5 ticks of 3",
        12..=15,
    ));

    // Move foe far outside 350u aura (east(1000)): 0.5s linger still ticks DPS in live Dota 7029!
    s.hero(foe).at(arena_east(1000)).hold();
    let mk_out = s.checkpoint();
    s.advance(0.7.s());
    s.observe(foe).silenced.assert_false();
    s.observe_damage_since(mk_out, foe)
        .assert_in(Interval::data(
            "0.5s linger outside the aura = 4..=5 ticks of 3 (vs dotaoss 0)",
            12..=15,
        ));
}

#[test]
fn midnight_feast_ranks_passive_heal_day_vs_night_l25r_creep_and_break() {
    // Midnight Feast passive: attack_heal 12/16/20/24 (+100 L25R TalentSlot::of::<7>() -> 124), breakable.
    // Creep heal is 60% of hero heal (124 * 0.6 = 74.4 + regen = ~80 in both live Dota 7029 & dotaoss).
    let (mut s, [ns, foe]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(25)
            .learn(Ab::MIDNIGHT_FEAST, 1)
            .item("item_hyperstone"),
        Seat::dire(HeroId::LINA).level(1).east(120).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_platemail",
        ]),
    ])
    .day()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Daytime R1 (12) and R4 (24) passive heal on hero attack.
    s.set_hp(ns, 500);
    s.advance(100.ms());
    let hp_r1 = s.observe(ns).hp;
    s.hero(ns).attack(foe).until_hit_on(foe);
    s.hero(ns).stop();
    (s.observe(ns).hp - hp_r1).assert_in(Interval::data(
        "R1 Midnight Feast Daytime hero heal (~12 + regen)",
        12..=24,
    ));

    s.hero(ns).learn(Ab::MIDNIGHT_FEAST, 3);
    s.set_hp(ns, 500);
    s.advance(100.ms());
    let hp_r4 = s.observe(ns).hp;
    s.hero(ns).attack(foe).until_hit_on(foe);
    s.hero(ns).stop();
    (s.observe(ns).hp - hp_r4).assert_in(Interval::data(
        "R4 Midnight Feast Daytime hero heal (~24 + regen)",
        24..=38,
    ));

    // 2. L25R (+100 -> 124 heal) at Night vs Break!
    s.time_of_day(true);
    s.hero(ns)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<7>());
    s.set_hp(ns, 500);
    s.advance(100.ms());
    let hp_tal = s.observe(ns).hp;
    s.hero(ns).attack(foe).until_hit_on(foe);
    s.hero(ns).stop();
    (s.observe(ns).hp - hp_tal).assert_in(Interval::data(
        "R4+L25R Midnight Feast hero heal (124 + regen)",
        122..=140,
    ));

    // Break suppresses passive attack heal completely (regen only).
    s.hero(foe).control(ns, ControlKind::Break, 4.s());
    s.set_hp(ns, 500);
    s.advance(100.ms());
    let hp_brk = s.observe(ns).hp;
    s.hero(ns).attack(foe).until_hit_on(foe);
    s.hero(ns).stop();
    (s.observe(ns).hp - hp_brk).assert_in(Interval::data(
        "Broken NS gets 0 Midnight Feast passive heal (regen only)",
        0..=14,
    ));
    s.wait_status_end(ns, Sf::BROKEN);

    // 3. Creep attack heal with L25R (124 * 60% = 74.4 + regen = ~80 in both engines!).
    let creep = s.spawn_demo_melee_creep(ns, Team::Dire, arena_offset(0, -140));
    s.unit(creep).hold();
    s.set_hp(ns, 500);
    s.advance(100.ms());
    let hp_creep = s.observe(ns).hp;
    s.hero(ns).attack(creep).until_hit_on(creep);
    s.hero(ns).stop();
    (s.observe(ns).hp - hp_creep).assert_in(Interval::data(
        "R4+L25R Midnight Feast creep heal (60% = ~74 + regen = ~80)",
        72..=88,
    ));
}

#[test]
fn midnight_feast_active_devour_night_only_targets_hp_mp_restore_and_break() {
    // Midnight Feast active: Night-only, range 125, CD 39/36/33/30s, kills lane/neutral creep
    // (rejects Day, Ancient Black Dragon, Spirit Bear, enemy hero), restores 12/16/20/24% max HP
    // and 10/12/14/16% max Mana. Also verifies active devour works while Broken!
    // L10 NS + Energy Booster: max_hp 1200 (24% = 288), max_mana 673 (16% = 108).
    let (mut s, [ns, foe, ld]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(10)
            .learn(Ab::MIDNIGHT_FEAST, 4)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA).level(1).east(110),
        Seat::dire(HeroId::LONE_DRUID).level(1).offset(0, 260),
    ])
    .day()
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(ns, Team::Dire, arena_offset(0, -110));
    let ancient = s.spawn_demo_neutral_at(ns, NeutralKind::BlackDragon, arena_offset(-110, 0));
    s.unit(creep).hold();
    s.unit(ancient).hold();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_offset(0, 110)).hold();
    s.advance(100.ms());

    // 1. Daytime: devour rejected, creep survives, CD stays 0.
    s.hero(ns)
        .try_cast_on(Ab::MIDNIGHT_FEAST, creep)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(creep).alive.assert_true();
    s.observe(ns)
        .ability(Ab::MIDNIGHT_FEAST)
        .cooldown
        .assert_in(Interval::data(
            "Day rejected CD=0",
            Duration::ZERO..=100.ms(),
        ));

    // 2. Nighttime: rejects enemy hero, Ancient Black Dragon, and Spirit Bear (CreepHero).
    s.time_of_day(true);
    s.advance(100.ms());
    s.hero(ns)
        .try_cast_on(Ab::MIDNIGHT_FEAST, foe)
        .allow_rejected();
    s.advance(150.ms());
    s.observe(foe).alive.assert_true();
    for invalid in [ancient, bear] {
        s.hero(ns)
            .try_cast_on(Ab::MIDNIGHT_FEAST, invalid)
            .allow_rejected();
        s.advance(150.ms());
        s.observe(invalid).alive.assert_true();
    }

    // 3. Nighttime R4 devour on Dire melee creep: restores 24% max HP (288) & 16% max Mana (108)!
    s.set_hp(ns, 400);
    s.set_mana(ns, 100);
    s.advance(100.ms());
    let hp0 = s.observe(ns).hp;
    s.hero(ns).cast_on(Ab::MIDNIGHT_FEAST, creep).until_cast();
    s.advance(100.ms());
    s.observe(creep).alive.assert_false();
    (s.observe(ns).hp - hp0).assert_in(Interval::data(
        "R4 Devour restores 24% max HP (~288)",
        282..=298,
    ));
    s.observe(ns).mana.assert_in(Interval::data(
        "R4 Devour mana after 100 + 108 (~208)",
        202..=216,
    ));
    s.observe(ns)
        .ability(Ab::MIDNIGHT_FEAST)
        .cooldown
        .assert_in(Interval::data(
            "R4 Devour CD = 30s",
            29_600.ms()..=30_100.ms(),
        ));

    // 4. Active devour while Broken still kills creep and restores 24% max HP!
    // Move foe & bear out of attack range so no stray hits confound HP delta.
    s.hero(foe).at(arena_east(400)).hold();
    s.unit(bear).at(arena_offset(200, 220)).hold();
    let creep2 = s.spawn_demo_melee_creep(ns, Team::Dire, arena_offset(0, -110));
    s.unit(creep2).hold();
    s.hero(ns).refresh_hero(true, true);
    s.hero(foe).control(ns, ControlKind::Break, 4.s());
    s.set_hp(ns, 400);
    s.advance(100.ms());
    let hp_brk = s.observe(ns).hp;
    s.hero(ns)
        .try_cast_on(Ab::MIDNIGHT_FEAST, creep2)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(creep2).alive.assert_false();
    (s.observe(ns).hp - hp_brk).assert_in(Interval::data(
        "Devour under Break still heals 24% max HP (~288)",
        282..=298,
    ));
}

#[test]
fn dark_ascension_ranks_forced_night_damage_flying_talents_dispel_and_death_aegis() {
    // Dark Ascension: mana 125/175/225, CD 140/135/130s (-35s L25L -> 95s), duration 30s,
    // bonus damage +50/100/150 (+25 L15R -> +175), forces Night (enabling Hunter MS, Void
    // ministun, Midnight Feast active devour), flying movement, undispellable, night survives death!
    // L25 NS + 2x Energy Booster: INT 15+24*1.6 = 53.4 -> 53 -> max_mana = 75 + 53*12 + 500 = 1211.
    let (mut s, [ns, foe]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(25)
            .skills(&[(Ab::VOID, 4), (Ab::MIDNIGHT_FEAST, 4)])
            .items(["item_energy_booster", "item_energy_booster", "item_aegis"]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(250)
            .item("item_dagon_5"),
    ])
    .day()
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(ns, Team::Dire, arena_offset(0, -110));
    s.unit(creep).hold();
    s.advance(100.ms());

    // Baseline Daytime stats at L25: STR 23+72=95 -> avg dmg 137, MS 295.
    s.observe(ns).attack_damage.assert_eq(137);
    s.observe(ns).move_speed.assert_eq(fx(295));

    // 1. Ranks 1..3 bonus damage (+50/+100/+150), mana (1211 - 125/175/225), CD (140/135/130s)!
    // Wait for each 30s buff to expire before the next fresh cast (live Dota 7029 caches
    // bonus_damage in OnCreated and does not re-read upgraded rank on refresh).
    for (idx, (bonus_dmg, exp_mana_left, exp_cd_ms)) in [
        (50, 1211 - 125, 140_000u64),
        (100, 1211 - 175, 135_000),
        (150, 1211 - 225, 130_000),
    ]
    .into_iter()
    .enumerate()
    {
        if idx > 0 {
            s.advance(30.5.s());
        }
        s.hero(ns)
            .learn(Ab::DARK_ASCENSION, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(ns).cast(Ab::DARK_ASCENSION).until_cast();
        s.advance(50.ms());
        s.observe(ns).mana.assert_in(Interval::data(
            "Dark Ascension rank remaining mana",
            (exp_mana_left - 4)..=(exp_mana_left + 4),
        ));
        s.observe(ns).has_effect(Ef::DARK_ASCENSION).assert_true();
        s.observe(ns).attack_damage.assert_eq(137 + bonus_dmg);
        s.observe(ns)
            .ability(Ab::DARK_ASCENSION)
            .cooldown
            .assert_in(Interval::data(
                "Dark Ascension rank CD",
                Duration::from_millis(exp_cd_ms - 500)..=Duration::from_millis(exp_cd_ms + 100),
            ));
    }

    // 2. Forced Night enables Hunter in the Night MS (L25: +40% -> 413.0),
    //    Void Night ministun, and Midnight Feast active devour!
    s.observe(ns).move_speed.assert_eq(fx(413));
    s.hero(ns).cast_on(Ab::VOID, foe).until_cast();
    s.observe(foe).stunned.assert_true();
    s.hero(ns).cast_on(Ab::MIDNIGHT_FEAST, creep).until_cast();
    s.advance(100.ms());
    s.observe(creep).alive.assert_false();

    // 3. Undispellable (Strong dispel on NS leaves Dark Ascension & +150 dmg intact).
    s.dispel(ns, true, true);
    s.advance(100.ms());
    s.observe(ns).has_effect(Ef::DARK_ASCENSION).assert_true();
    s.observe(ns).attack_damage.assert_eq(287);

    // 4. L15R (+25 bonus dmg -> +175 = 312) and L25L (-35s CD -> 95s) on a fresh cast!
    s.advance(30.5.s());
    s.hero(ns)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ns).cast(Ab::DARK_ASCENSION).until_cast();
    s.advance(50.ms());
    s.observe(ns).attack_damage.assert_eq(312);
    s.observe(ns)
        .ability(Ab::DARK_ASCENSION)
        .cooldown
        .assert_in(Interval::data(
            "L25L Dark Ascension CD = 95s",
            94_500.ms()..=95_100.ms(),
        ));

    // 5. Forced Night survives Aegis reincarnation (Void still ministuns after Aegis pops!).
    s.set_hp(ns, 100);
    s.hero(foe).use_item_on("item_dagon_5", ns).until_hit();
    s.advance(5.5.s());
    s.observe(ns).alive.assert_true();
    s.observe(ns).move_speed.assert_eq(fx(413));
    s.hero(ns)
        .refresh_hero(true, true)
        .cast_on(Ab::VOID, foe)
        .until_cast();
    s.observe(foe).stunned.assert_true();
}

#[test]
fn night_stalker_legacy_ability_draft_vision_reset_and_roshan_shard() {
    // Preserves non-VScript legacy coverage: vision_radius (800 Day / 1800 Night), Ability Draft
    // on Axe, reset_hero clearing Dark Ascension night, dark ascension night surviving real death,
    // item_aghanims_shard_roshan, and Midnight Feast Inflictor::Ability heal accounting.
    let (mut s, [ns, foe]) = TestServer::arena([
        rad(HeroId::NIGHT_STALKER, 12, &[(Ab::DARK_ASCENSION, 2)]),
        Seat::dire(HeroId::PUDGE).east(250),
    ])
    .day()
    .passive()
    .build();

    assert!(!s.is_night());
    assert_eq!(s.view(ns).vision_radius, Some(Fixed::from_int(800)));
    s.time_of_day(true);
    assert_eq!(s.view(ns).vision_radius, Some(Fixed::from_int(1800)));

    // Dark Ascension forces night from Day, night survives death, and reset_hero clears night.
    s.time_of_day(false);
    assert!(!s.is_night());
    s.hero(ns).cast(Ab::DARK_ASCENSION).until_cast();
    assert!(s.is_night());
    s.expect_status(ns, Sf::FLYING_MOVEMENT);
    s.hero(ns).suicide();
    s.wait_death(ns);
    s.advance(200.ms());
    assert!(s.is_night());
    s.hero(ns).respawn().reset_hero();
    assert!(!s.is_night());
    let _ = foe;

    // Ability Draft: Hunter in the Night + Void on Axe.
    let kits = vec![
        DraftedKit::new(
            SlotId::of::<0>(),
            vec![
                Ab::VOID,
                Ab::HUNTER_IN_THE_NIGHT,
                Ab::CRIPPLING_FEAR,
                Ab::DARK_ASCENSION,
            ],
        ),
        pudge_kit(1),
    ];
    let (mut s_ad, [axe, pudge]) = TestServer::builder()
        .arena_defaults()
        .day()
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            rad(HeroId::AXE, 7, &[(Ab::VOID, 4)]).at(ARENA_WEST),
            Seat::dire(HeroId::PUDGE).east(250),
        ])
        .passive()
        .build();
    assert_eq!(s_ad.view(axe).move_speed, Fixed::from_int(315));
    s_ad.time_of_day(true);
    assert_eq!(s_ad.view(axe).move_speed, Fixed::from_ratio(4032, 10));
    assert_eq!(cast_dmg(&mut s_ad, axe, Ab::VOID, pudge, pudge), [234]);
    s_ad.expect_effect(pudge, Ef::STUNNED);

    // Midnight Feast heal inflictor + creep penalty check in dotaoss.
    let (mut s_mf, [ns_mf, axe_mf]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER).learn(Ab::MIDNIGHT_FEAST, 1),
        Seat::dire(HeroId::AXE).east(130),
    ])
    .night()
    .build();
    let inf = Inflictor::Ability(Ab::MIDNIGHT_FEAST);
    s_mf.hero(ns_mf).set_pools(60, 100);
    let hero_heal = s_mf
        .measure(ns_mf, |s| {
            s.hero(ns_mf).attack(axe_mf).until_hit_within(2.s());
            s.hero(ns_mf).stop();
        })
        .heals()
        .by(inf)
        .amounts()[0];
    s_mf.hero(ns_mf).at(ARENA_WEST).set_pools(60, 100);
    s_mf.hero(axe_mf).at(ARENA_EAST);
    s_mf.create_creeps(ns_mf, true, arena_east(130));
    let ns_pos = s_mf.view(ns_mf).pos;
    let creep = s_mf
        .find_units(ns_mf, |u| {
            u.team == Team::Dire && u.kind == UnitKind::CreepMelee
        })
        .into_iter()
        .min_by_key(|&u| s_mf.unit_view(u).pos.distance_squared(ns_pos))
        .expect("Dire melee creep");
    let creep_heal = s_mf
        .measure(ns_mf, |s| {
            s.hero(ns_mf).attack(creep).until_hit_within(2.s());
        })
        .heals()
        .by(inf)
        .amounts()[0];
    assert_eq!(
        (hero_heal, creep_heal),
        (
            12,
            Fixed::from_int(12)
                .scale_pct(rules::LIFESTEAL_CREEP_PCT)
                .to_int()
        )
    );

    // Roshan Aghanim's Shard consumable grants shard flag.
    let (mut s_sh, [ns_sh, _]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(18)
            .max_abilities()
            .item("item_aghanims_shard_roshan")
            .refresh(),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();
    s_sh.hero(ns_sh)
        .use_item("item_aghanims_shard_roshan")
        .until_cast_within(1.s());
    assert!(s_sh.player(ns_sh).has_shard());
}
