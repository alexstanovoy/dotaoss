//! Arctic Burn (including Scepter toggle) and Splinter Blast tests for Winter Wyvern.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::helpers::fountain;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use super::fx;

fn ww() -> Seat {
    Seat::rad(HeroId::WINTER_WYVERN)
}

fn lina_at(x: i32) -> Seat {
    Seat::dire(HeroId::LINA).east(x)
}

#[test]
fn arctic_burn_rank_sweep_cd_mana_range_slow_timeline_talents_and_dispel() {
    // Arctic Burn R1..R4: mana 100/105/110/115, CD 29/26/23/20s, duration 7/8/9/10s,
    // bonus range +250/275/300/325 (base 450 -> 700/725/750/775),
    // slow -15/20/25/30% (+10% L20R TalentSlot::of::<5>() -> -40%),
    // DoT 4/6/8/10% current HP/s over 3s (0.5s ticks, +3s L15R TalentSlot::of::<3>() -> 6s),
    // non-lethal, Basic dispellable debuff, flight buff undispellable.
    let (mut s, [hero, lina, oracle]) = TestServer::arena([
        ww().level(20),
        lina_at(700).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
        Seat::dire(HeroId::ORACLE)
            .at(arena_offset(350, 220))
            .level(7)
            .learn(Ab::FORTUNES_END, 4),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // L20 WW: INT = 26 + 19*3.6 = 94.4 -> 94 -> max_mana = 75 + 12*94 = 1203.
    let cases = [
        (100, 29_000u64, 2465i32), // -15% on 290 = 246.5
        (105, 26_000, 2320),       // -20% on 290 = 232.0
        (110, 23_000, 2175),       // -25% on 290 = 217.5
        (115, 20_000, 2030),       // -30% on 290 = 203.0
    ];
    for (mana, cd_ms, slow_tenths) in cases {
        s.hero(hero)
            .learn(Ab::ARCTIC_BURN, 1)
            .refresh_hero(true, true);
        s.hero(lina).refresh_hero(true, true);
        s.dispel(lina, false, false);
        s.advance(100.ms());
        s.hero(hero).cast(Ab::ARCTIC_BURN).until_cast();
        s.advance(100.ms());
        s.observe(hero)
            .has_effect(Ef::ARCTIC_BURN_FLIGHT)
            .assert_true();
        s.observe(hero)
            .ability(Ab::ARCTIC_BURN)
            .cooldown
            .assert_in(Interval::data(
                "Arctic Burn rank CD",
                Duration::from_millis(cd_ms - 500)..=Duration::from_millis(cd_ms + 100),
            ));
        s.observe(hero).mana.assert_in(Interval::data(
            "Arctic Burn mana spent from 1203",
            (1203 - mana - 3)..=(1203 - mana + 3),
        ));
        // Attack Lina at 700u without walking (base range 450 + 250..325 = 700..775)!
        s.hero(hero).attack(lina).until_hit().stop();
        s.advance(100.ms());
        s.observe(hero).pos.assert_within(
            ARENA_WEST,
            Interval::data(
                "Arctic Burn attacks at 700u without walking",
                fx(0)..=fx(10),
            ),
        );
        s.observe(lina)
            .has_effect(Ef::ARCTIC_BURN_SLOW)
            .assert_true();
        s.observe(lina).move_speed.assert_ratio(
            slow_tenths,
            10,
            "Arctic Burn rank slow on 290 MS Lina",
        );
        // Wait out flight before next rank.
        s.advance(10.5.s());
    }

    // L15R (+3s burn duration -> 6s) + L20R (+10% slow -> -40% = 174 MS) + DoT timeline + Basic dispel.
    s.hero(hero)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(lina).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(hero).cast(Ab::ARCTIC_BURN).until_cast();
    s.advance(100.ms());

    // Flight buff is undispellable by enemy Basic dispel (Oracle Fortune's End).
    s.hero(oracle).cast_on(Ab::FORTUNES_END, hero).until_cast();
    s.advance(800.ms());
    s.observe(hero)
        .has_effect(Ef::ARCTIC_BURN_FLIGHT)
        .assert_true();

    // Hit Lina (1620 max HP): L20R slow = -40% -> 174 MS, 6s burn duration (still active at t=4.2s!).
    s.hero(hero).attack(lina).until_hit().stop();
    let mk_dot = s.checkpoint();
    s.advance(200.ms());
    s.observe(lina).move_speed.assert_eq(fx(174));
    // Timeline: t=1.2s (~2 ticks of 5% cur HP * 0.715 MR ≈ ~108 dmg), t=4.2s (still burning past 3s base!).
    s.advance(1.0.s());
    s.observe_damage_since(mk_dot, lina)
        .assert_in(Interval::data("R4 Arctic Burn 1.2s DoT timeline", 90..=165));
    s.advance(3.0.s());
    s.observe(lina)
        .has_effect(Ef::ARCTIC_BURN_SLOW)
        .assert_true();
    // Basic dispel clears ARCTIC_BURN_SLOW immediately.
    s.dispel(lina, false, false);
    s.advance(100.ms());
    s.observe(lina)
        .has_effect(Ef::ARCTIC_BURN_SLOW)
        .assert_false();
    s.observe(lina).move_speed.assert_eq(fx(290));
}

#[test]
fn arctic_burn_non_lethal_and_bkb_dormant_slow_with_40pct_dot() {
    // 1. Non-lethal: low-HP enemy (80 HP -> ~33 HP after attack) survives full Arctic Burn DoT at >= 1 HP!
    // 2. BKB: Arctic Burn debuff attaches dormant (MS stays 290) and deals 40% Magical DoT!
    let (mut s, [hero, low_foe, bkb_foe]) = TestServer::arena([
        ww().level(7).learn(Ab::ARCTIC_BURN, 4),
        lina_at(350),
        Seat::dire(HeroId::LINA).at(arena_offset(350, 220)).items([
            "item_black_king_bar",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Non-lethal check on 80 HP Lina.
    s.hero(hero).cast(Ab::ARCTIC_BURN).until_cast();
    s.advance(100.ms());
    s.set_hp(low_foe, 80);
    s.hero(hero).attack(low_foe).until_hit().stop();
    s.advance(3.5.s());
    s.observe(low_foe).alive.assert_true();

    // 2. BKB check on bkb_foe: MS stays 290 (dormant slow), debuff attached, DoT deals 40% Magical!
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let mk_bkb = s.checkpoint();
    s.hero(hero).attack(bkb_foe).until_hit().stop();
    s.advance(200.ms());
    s.observe(bkb_foe).move_speed.assert_eq(fx(290));
    s.observe(bkb_foe)
        .has_effect(Ef::ARCTIC_BURN_SLOW)
        .assert_true();
    // After 3.2s of burn on ~1320 HP BKB Lina (0.715*0.4=0.286): attack (~52) + 6 ticks (~100) ≈ ~152 dmg!
    s.advance(3.2.s());
    s.observe_damage_since(mk_bkb, bkb_foe)
        .assert_in(Interval::data(
            "Arctic Burn vs BKB deals attack + 40% Magical DoT (~140..175)",
            125..=190,
        ));
}

#[test]
fn arctic_burn_repeat_target_and_max_attacks_five_probe() {
    // Probe 1: Hit foe1 once, Basic-dispel ARCTIC_BURN_SLOW, hit foe1 a 2nd time in the same
    // non-Scepter flight -> does live Dota 7029 re-apply ARCTIC_BURN_SLOW or limit to once per enemy?
    // Probe 2: After 5 total attacks during non-Scepter flight, hit fresh foe2 (attack #6):
    // does foe2 get ARCTIC_BURN_SLOW or does `max_attacks: 5` cap it?
    let (mut s, [hero, foe1, foe2]) = TestServer::arena([
        ww().level(7)
            .learn(Ab::ARCTIC_BURN, 4)
            .items(["item_moon_shard", "item_moon_shard"]),
        lina_at(300).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_platemail",
        ]),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(300, 180))
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(hero).cast(Ab::ARCTIC_BURN).until_cast();
    s.advance(100.ms());
    // Attack #1 on foe1 -> slowed to 203 MS.
    s.hero(hero).attack(foe1).until_hit().stop();
    s.advance(100.ms());
    s.observe(foe1).move_speed.assert_eq(fx(203));
    // Dispel foe1, then Attack #2 on foe1 -> check if re-applied!
    s.dispel(foe1, false, false);
    s.advance(100.ms());
    s.observe(foe1).move_speed.assert_eq(fx(290));
    s.hero(hero).attack(foe1).until_hit().stop();
    s.advance(100.ms());
    s.observe(foe1)
        .has_effect(Ef::ARCTIC_BURN_SLOW)
        .assert_true();

    // Attacks #3, #4, #5 on foe1, then Attack #6 on fresh foe2!
    for _ in 0..3 {
        s.hero(hero).attack(foe1).until_hit().stop();
    }
    s.hero(hero).attack(foe2).until_hit().stop();
    s.advance(100.ms());
    s.observe(foe2)
        .has_effect(Ef::ARCTIC_BURN_SLOW)
        .assert_true();
}

#[test]
fn arctic_burn_bonus_projectile_speed_lands_faster_than_base() {
    // L1 WW (116 AS, base proj speed 700, Arctic Burn +500 -> 1200) vs Lina at 450u:
    //   Control (no Arctic Burn): 0.215s windup + 450/700 (0.643s) = ~0.86s -> 0 dmg at t=0.68s!
    //   With Arctic Burn (+500 speed -> 1200): 0.215s + 450/1200 (0.375s) = ~0.59s -> HIT at t=0.68s!
    let (mut s, [hero, lina]) = TestServer::arena([
        ww().level(1).learn(Ab::ARCTIC_BURN, 1),
        lina_at(450).item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // Pre-face Lina so turn time = 0.
    s.hero(hero).attack(lina).until_hit().stop();
    s.advance(2.0.s());

    // Control without Arctic Burn: at t=0.68s projectile is still in flight (0 dmg).
    let mk_ctrl = s.checkpoint();
    s.hero(hero).attack(lina);
    s.advance(680.ms());
    s.hero(hero).stop();
    s.observe_damage_since(mk_ctrl, lina).assert_eq(0);
    s.advance(2.0.s());

    // With Arctic Burn active (+500 projectile speed -> 1200): lands before t=680ms!
    s.hero(hero).cast(Ab::ARCTIC_BURN).until_cast();
    s.advance(100.ms());
    let mk_ab = s.checkpoint();
    s.hero(hero).attack(lina);
    s.advance(680.ms());
    s.hero(hero).stop();
    s.observe_damage_since(mk_ab, lina)
        .assert_in(Interval::data(
            "Arctic Burn +500 projectile speed (1200) lands by t=680ms (~35..60)",
            30..=65,
        ));
}

#[test]
fn arctic_burn_scepter_grants_25pct_ms_and_backpack_removes_ms_bonus() {
    // Scepter Arctic Burn grants +25% MS (285 * 1.25 = 356.25 MS) and spends 115 activation mana;
    // backpacking Scepter removes the +25% MS bonus (returns to 285 MS).
    // (Note: Scepter toggle-off and 20 mana/s drain are verified in legacy_non_vscript.rs because
    // dotaoss_testkit's VScript recorder emits CAST_NO_TARGET for dynamically-upgraded toggles.)
    let (mut s, [hero, _foe]) = TestServer::arena([
        ww().level(7)
            .learn(Ab::ARCTIC_BURN, 4)
            .item("item_ultimate_scepter"),
        lina_at(900),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(hero).cast(Ab::ARCTIC_BURN);
    s.advance(100.ms());
    s.observe(hero)
        .has_effect(Ef::ARCTIC_BURN_FLIGHT)
        .assert_true();
    s.observe(hero).move_speed.assert_in(Interval::data(
        "Scepter Arctic Burn +25% MS on 285 = 356.25",
        fx(355)..=fx(358),
    ));

    s.hero(hero).backpack("item_ultimate_scepter", 0);
    s.advance(500.ms());
    s.observe(hero).move_speed.assert_eq(fx(285));
}

#[test]
fn splinter_blast_ranks_ally_primary_talents_kaya_dispel_and_tp_cancel() {
    // Splinter Blast R1..R4: mana 105/115/125/135, CD 6s, split radius 500 (+175 L15L TalentSlot::of::<2>() = 675),
    // dmg 80/160/240/320 (+90 L20L TalentSlot::of::<4>() = 410), slow -27/30/33/36% 4s (Basic dispellable),
    // L25L (TalentSlot::of::<6>()) +1s stun (cancels TP Scroll), primary takes 0 dmg/slow, ally valid primary!
    // On L1 Lina (0.715 MR, 290 MS):
    //   R1: 57.2 dmg, -27% -> 211.7 MS; R2: 114.4, -30% -> 203.0;
    //   R3: 171.6, -33% -> 194.3; R4: 228.8, -36% -> 185.6;
    //   R4+L20L: 410*0.715 = 293.15; +Kaya 6%: 410*1.06*0.715 = 310.74.
    let (mut s, [hero, primary, sec_in, sec_far, ally]) = TestServer::arena([
        ww().level(25),
        lina_at(450).item("item_vitality_booster"),
        lina_at(650).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_tpscroll",
        ]),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(1050, 0))
            .item("item_vitality_booster"),
        Seat::rad(HeroId::SVEN).at(arena_offset(450, 150)),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // L25 WW: INT = 26 + 24*3.6 = 112.4 -> 112 -> max_mana = 75 + 12*112 = 1419.
    let cases = [
        (105, 55..=60, 2117i32),
        (115, 112..=118, 2030),
        (125, 168..=175, 1943),
        (135, 225..=233, 1856),
    ];
    for (mana, dmg_range, slow_tenths) in cases {
        s.hero(hero)
            .learn(Ab::SPLINTER_BLAST, 1)
            .refresh_hero(true, true);
        s.hero(primary).refresh_hero(true, true);
        s.hero(sec_in).refresh_hero(true, true);
        s.dispel(sec_in, false, false);
        s.advance(100.ms());
        let mk = s.checkpoint();
        s.hero(hero)
            .cast_on(Ab::SPLINTER_BLAST, primary)
            .until_cast();
        s.advance(100.ms());
        s.observe(hero)
            .ability(Ab::SPLINTER_BLAST)
            .cooldown
            .assert_in(Interval::data(
                "Splinter Blast 6s CD",
                Duration::from_millis(5500)..=Duration::from_millis(6100),
            ));
        s.observe(hero).mana.assert_in(Interval::data(
            "Splinter Blast mana spent from 1419",
            (1419 - mana - 3)..=(1419 - mana + 3),
        ));
        s.advance(1.1.s());
        // Primary takes 0 dmg and NO slow; sec_in (200u from primary) takes exact dmg + slow;
        // sec_far (600u from primary, outside base 500u split radius) untouched!
        s.observe_damage_since(mk, primary).assert_eq(0);
        s.observe(primary)
            .has_effect(Ef::SPLINTER_BLAST_SLOW)
            .assert_false();
        s.observe_damage_since(mk, sec_in).assert_in(Interval::data(
            "Splinter Blast rank damage on L1 Lina",
            dmg_range,
        ));
        s.observe(sec_in)
            .has_effect(Ef::SPLINTER_BLAST_SLOW)
            .assert_true();
        s.observe(sec_in).move_speed.assert_ratio(
            slow_tenths,
            10,
            "Splinter Blast rank slow on 290 MS",
        );
        s.observe_damage_since(mk, sec_far).assert_eq(0);
    }

    // Basic dispel clears SPLINTER_BLAST_SLOW.
    s.dispel(sec_in, false, false);
    s.advance(100.ms());
    s.observe(sec_in)
        .has_effect(Ef::SPLINTER_BLAST_SLOW)
        .assert_false();
    s.observe(sec_in).move_speed.assert_eq(fx(290));

    // Ally primary target works (ally takes 0 dmg; nearby enemy primary at 150u takes R4 228.8 dmg!).
    s.hero(hero).refresh_hero(true, true);
    s.hero(primary).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_ally = s.checkpoint();
    s.hero(hero).cast_on(Ab::SPLINTER_BLAST, ally).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(mk_ally, ally).assert_eq(0);
    s.observe_damage_since(mk_ally, primary)
        .assert_in(Interval::data(
            "Ally-targeted Splinter Blast hits nearby enemy (~228.8)",
            225..=233,
        ));

    // L15L (+175 radius -> 675 hits sec_far at 600u!), L20L (+90 dmg -> 410), L25L (+1s stun cancels TP!), Kaya +6%!
    s.hero(hero)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>())
        .item("item_kaya")
        .refresh_hero(true, true);
    s.hero(sec_in).refresh_hero(true, true);
    s.hero(sec_far).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_tal = s.checkpoint();
    s.hero(sec_in)
        .use_item_on("item_tpscroll", fountain(Team::Dire));
    s.advance(300.ms());
    s.hero(hero)
        .cast_on(Ab::SPLINTER_BLAST, primary)
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(mk_tal, sec_in)
        .assert_in(Interval::data(
            "L20L R4 Splinter Blast + Kaya (410*1.06*0.715 = 310.74)",
            306..=315,
        ));
    s.observe_damage_since(mk_tal, sec_far)
        .assert_in(Interval::data(
            "L15L 675u split radius reaches sec_far at 600u (~310.74)",
            306..=315,
        ));
    s.advance(2.5.s());
    s.observe(sec_in).pos.assert_within(
        arena_east(650),
        Interval::data("L25L Splinter Blast stun cancels TP Scroll", fx(0)..=fx(32)),
    );
}

#[test]
fn splinter_blast_secondary_bkb_does_not_stun_or_slow_and_takes_40pct_dmg() {
    // Probe: `winter_wyvern.rs:321` hardcodes `pierces_bkb: true` on secondary Splinter Blast projectiles,
    // even though KV has `pierces_immunity: Some(false)`!
    // Control: non-BKB secondary (sec_normal) takes full L20L+R4 dmg (~293) and is stunned by L25L +1s stun.
    // Test: BKB secondary (sec_bkb) must NOT be stunned (stunned=false), must NOT be slowed (290 MS),
    // and takes 40% BKB-reduced Magical dmg (410 * 0.715 * 0.4 = 117.26)!
    let (mut s, [hero, primary, sec_normal, sec_bkb]) = TestServer::arena([
        ww().level(25)
            .learn(Ab::SPLINTER_BLAST, 4)
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<6>()),
        lina_at(450).item("item_vitality_booster"),
        lina_at(650).item("item_vitality_booster"),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(450, 200))
            .items(["item_black_king_bar", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(sec_bkb).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::SPLINTER_BLAST, primary)
        .until_cast();
    s.advance(750.ms());
    // In-test control passing in both engines: non-BKB secondary is stunned and takes ~293 dmg.
    s.observe(sec_normal).stunned.assert_true();
    s.observe_damage_since(mk, sec_normal)
        .assert_in(Interval::data(
            "non-BKB secondary takes full L20L R4 410 * 0.715 = 293.15",
            288..=298,
        ));
    // BKB secondary: NOT stunned, NOT slowed (290 MS), and takes 40% Magical dmg (~117)!
    s.observe(sec_bkb).stunned.assert_false();
    s.observe(sec_bkb).move_speed.assert_eq(fx(290));
    s.observe_damage_since(mk, sec_bkb)
        .assert_in(Interval::data(
            "BKB secondary takes 40% Magical dmg (410*0.715*0.4 = 117.26)",
            112..=123,
        ));
}

#[test]
fn splinter_blast_linkens_lotus_and_bkb_primary_probe() {
    // 1. Linken's Sphere on primary enemy blocks shatter completely (0 dmg to neighbor).
    // 2. Lotus Orb on primary enemy reflects Splinter Blast back onto WW (damaging WW's ally!).
    // 3. Probe: BKB enemy primary target — does Splinter Blast still shatter onto nearby non-BKB enemy?
    let (mut s, [hero, ww_ally, primary, neighbor]) = TestServer::arena([
        ww().level(7).learn(Ab::SPLINTER_BLAST, 4),
        Seat::rad(HeroId::LINA).at(arena_offset(-150, 0)),
        lina_at(450).items([
            "item_sphere",
            "item_lotus_orb",
            "item_black_king_bar",
            "item_vitality_booster",
        ]),
        lina_at(650).item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Linken's blocks primary shatter.
    let mk_link = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::SPLINTER_BLAST, primary)
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(mk_link, neighbor).assert_eq(0);

    // 2. Backpack Linken's; Lotus Orb reflects Splinter Blast onto WW -> damages ww_ally (~228.8)!
    s.hero(primary).backpack("item_sphere", 0);
    s.hero(hero).refresh_hero(true, true);
    s.hero(primary)
        .use_item_on("item_lotus_orb", primary)
        .until_cast();
    s.advance(100.ms());
    let mk_lot = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::SPLINTER_BLAST, primary)
        .until_cast();
    s.advance(1.6.s());
    s.observe_damage_since(mk_lot, neighbor)
        .assert_in(Interval::data(
            "Original Splinter Blast hits neighbor (~228.8)",
            224..=234,
        ));
    s.observe_damage_since(mk_lot, ww_ally)
        .assert_in(Interval::data(
            "Lotus reflected Splinter Blast hits WW's ally (~228.8)",
            224..=234,
        ));

    // 3. Wait out Lotus Orb (6s); activate BKB on primary -> cast Splinter Blast on BKB primary -> shatters onto neighbor?
    s.advance(5.0.s());
    s.hero(hero).refresh_hero(true, true);
    s.hero(neighbor).refresh_hero(true, true);
    s.hero(primary).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let mk_bkb = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::SPLINTER_BLAST, primary)
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(mk_bkb, neighbor)
        .assert_in(Interval::data(
            "Splinter Blast on BKB primary still shatters onto non-BKB neighbor (~228.8)",
            224..=234,
        ));
}

/// Arctic Burn lowers Winter Wyvern's attack animation point from `0.25s` to `0.10s`.
/// Isolated from projectile speed by attacking Enchantress (R3 Untouchable `-200` AS -> minimum
/// `20` AS) at close range (`150u`), where windup drops from `1.25s` to `0.50s` (`0.75s` faster)
/// while projectile flight differs by only `0.09s`.
#[test]
fn arctic_burn_lowers_attack_point_to_point_one_seconds() {
    let (mut s, [hero, ench]) = TestServer::arena([
        ww().level(1).learn(Ab::ARCTIC_BURN, 1),
        Seat::dire(HeroId::ENCHANTRESS)
            .east(150)
            .level(18)
            .learn(Ab::UNTOUCHABLE, 3)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // Pre-face Enchantress so turn time is 0.
    s.hero(hero).face_toward(ench);
    s.advance(300.ms());

    // Control without Arctic Burn: 0.25 / 0.20 = 1.25s windup + 150/700 (0.21s) = ~1.46s.
    // At 0.90s still winding up (0 dmg); by 1.90s the shot has landed.
    let mk_base = s.checkpoint();
    s.hero(hero).attack(ench);
    s.advance(900.ms());
    s.observe_damage_since(mk_base, ench).total().assert_eq(0);
    s.advance(1.0.s());
    s.hero(hero).stop();
    s.observe_damage_since(mk_base, ench)
        .by_attack()
        .assert_in(Interval::data("base attack lands by 1.90s", 20..=55));

    // Wait for attack backswing/cooldown to clear completely, then activate Arctic Burn.
    s.advance(8.5.s());
    s.hero(hero).cast(Ab::ARCTIC_BURN).until_cast();
    s.advance(100.ms());

    // With Arctic Burn (attack_point 0.10s): 0.10 / 0.20 = 0.50s windup + 150/1200 (0.125s) = ~0.625s.
    // Live lands cleanly before 0.90s; dotaoss keeps 0.25s attack_point (~1.375s) -> 0 dmg at 0.90s!
    let mk_burn = s.checkpoint();
    s.hero(hero).attack(ench);
    s.advance(900.ms());
    s.hero(hero).stop();
    s.observe_damage_since(mk_burn, ench)
        .by_attack()
        .assert_in(Interval::data(
            "Arctic Burn 0.10s attack_point hits within 0.90s under Untouchable",
            20..=55,
        ));
}

/// Splinter Blast does not shatter secondary projectiles onto invisible enemies without True Sight.
#[test]
fn splinter_blast_does_not_shatter_onto_invisible_secondary_enemies() {
    let (mut s, [hero, primary, sec_vis, sec_invis]) = TestServer::arena([
        ww().level(7).learn(Ab::SPLINTER_BLAST, 4),
        lina_at(450).item("item_vitality_booster"),
        lina_at(650).item("item_vitality_booster"),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(450, 200))
            .items(["item_invis_sword", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(sec_invis).use_item("item_invis_sword").until_cast();
    s.advance(600.ms());
    s.observe(sec_invis).invisible.assert_true();

    let mk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::SPLINTER_BLAST, primary)
        .until_cast();
    s.advance(1.2.s());

    // Control: visible secondary takes full R4 Splinter Blast damage and slow.
    s.observe_damage_since(mk, sec_vis)
        .by_ability(Ab::SPLINTER_BLAST)
        .assert_in(Interval::data(
            "visible secondary R4 Splinter Blast",
            222..=236,
        ));
    s.observe(sec_vis)
        .has_effect(Ef::SPLINTER_BLAST_SLOW)
        .assert_true();

    // Invisible secondary without True Sight is skipped completely.
    s.observe_damage_since(mk, sec_invis).total().assert_eq(0);
    s.observe(sec_invis)
        .has_effect(Ef::SPLINTER_BLAST_SLOW)
        .assert_false();
}

/// Splinter Blast still shatters onto nearby secondary enemies when its primary target dies while
/// the projectile is in flight.
#[test]
fn splinter_blast_still_shatters_when_primary_target_dies_mid_flight() {
    let (mut s, [hero, primary, secondary]) = TestServer::arena([
        ww().level(7).learn(Ab::SPLINTER_BLAST, 4),
        lina_at(1000).item("item_vitality_booster"),
        lina_at(1150).item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: when primary stays alive, secondary takes full R4 Splinter Blast damage (229).
    let mk_ctrl = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::SPLINTER_BLAST, primary)
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(mk_ctrl, secondary)
        .by_ability(Ab::SPLINTER_BLAST)
        .assert_in(Interval::data(
            "alive primary shatters onto secondary",
            222..=236,
        ));

    // Reset, cast again from 1000u (~1.0s flight), and kill primary mid-flight at +200ms:
    // secondary still takes full R4 Splinter Blast damage (229) in both engines.
    s.hero(hero).refresh_hero(true, true);
    s.hero(secondary).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_dead = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::SPLINTER_BLAST, primary)
        .until_cast();
    s.advance(200.ms());
    s.hero(hero)
        .damage_on(primary, 1000, dotaoss_proto::DamageKind::Pure);
    s.advance(1.5.s());
    s.observe(primary).alive.assert_false();
    s.observe_damage_since(mk_dead, secondary)
        .by_ability(Ab::SPLINTER_BLAST)
        .assert_in(Interval::data(
            "dead primary mid-flight still shatters onto secondary",
            222..=236,
        ));
}

/// Splinter Blast can target an Ancient Black Dragon as its primary target and shatters onto
/// nearby enemy heroes (`229` magical damage at R4).
#[test]
fn splinter_blast_targets_ancient_black_dragon_and_shatters_onto_neighbors() {
    use dotaoss_core::NeutralKind;

    let (mut s, [hero, foe_ctrl, neighbor]) = TestServer::arena([
        ww().level(7).learn(Ab::SPLINTER_BLAST, 4),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(260, 180))
            .item("item_vitality_booster"),
        lina_at(420).item("item_vitality_booster"),
    ])
    .passive()
    .build();
    let dragon = s.spawn_demo_neutral_at(hero, NeutralKind::BlackDragon, arena_east(260));
    s.advance(100.ms());

    // Control: casting on a normal enemy hero at the same range shatters onto neighbor (229 dmg).
    let mk_ctrl = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::SPLINTER_BLAST, foe_ctrl)
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(mk_ctrl, neighbor)
        .by_ability(Ab::SPLINTER_BLAST)
        .assert_in(Interval::data(
            "hero primary shatters onto neighbor",
            222..=236,
        ));

    // Reset cooldown, then cast Splinter Blast directly on the Ancient Black Dragon:
    // spends cooldown and shatters onto nearby enemy hero for full R4 damage (229).
    s.hero(hero).refresh_hero(true, true);
    s.hero(neighbor).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_drag = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::SPLINTER_BLAST, dragon)
        .until_cast();
    s.advance(1.2.s());
    s.observe(hero)
        .ability(Ab::SPLINTER_BLAST)
        .cooldown
        .assert_in(Interval::data(
            "R4 Splinter Blast 7s CD after cast",
            4.5.s()..=6.2.s(),
        ));
    s.observe_damage_since(mk_drag, neighbor)
        .by_ability(Ab::SPLINTER_BLAST)
        .assert_in(Interval::data(
            "Ancient Black Dragon primary shatters onto neighbor",
            222..=236,
        ));
}

/// Winter Wyvern with a rank of Arctic Burn and a Sven 550 units away.
fn wyvern_and_sven() -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN)
            .level(7)
            .learn(Ab::ARCTIC_BURN, 1),
        Seat::dire(HeroId::SVEN)
            .east(550)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build()
}

#[test]
#[ignore = "pv3 RED: an attack from before the flight burns"]
fn arctic_burn_does_not_burn_with_an_attack_launched_before_it() {
    let (mut s, [wyvern, foe]) = wyvern_and_sven();
    s.hero(wyvern)
        .at(arena_east(100))
        .attack(foe)
        .until_launched();
    let launched = s.checkpoint();
    s.hero(wyvern).cast(Ab::ARCTIC_BURN);
    s.hero(wyvern).stop();
    s.advance(600.ms());
    // Control: the attack landed, in the flight.
    s.observe(wyvern)
        .has_effect(Ef::ARCTIC_BURN_FLIGHT)
        .assert_true();
    s.observe_damage_since(launched, foe)
        .by_attack()
        .assert_gt(0);
    s.observe(foe)
        .has_effect(Ef::ARCTIC_BURN_SLOW)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: an attack from the flight burns no more once the flight is over"]
fn arctic_burn_burns_with_an_attack_launched_in_it_that_lands_after_it() {
    let (mut s, [wyvern, foe]) = wyvern_and_sven();
    s.hero(wyvern).cast(Ab::ARCTIC_BURN).until_cast();
    s.wait_until(8.s(), "the flight nears its end", |s| {
        s.view(wyvern)
            .effect_remaining(Ef::ARCTIC_BURN_FLIGHT)
            .is_some_and(|left| left <= 350.ms())
    });
    s.hero(wyvern).attack(foe).until_launched();
    s.observe(wyvern)
        .has_effect(Ef::ARCTIC_BURN_FLIGHT)
        .assert_true();
    s.wait_effect_end(wyvern, Ef::ARCTIC_BURN_FLIGHT);
    s.hero(wyvern).stop();
    let ended = s.checkpoint();
    s.advance(400.ms());
    // Control: the attack landed, after the flight.
    s.observe_damage_since(ended, foe).by_attack().assert_gt(0);
    s.observe(foe)
        .has_effect(Ef::ARCTIC_BURN_SLOW)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: the burn of a nearly dead creep is cut to nothing"]
fn arctic_burn_still_hurts_a_creep_with_little_health_left() {
    let (mut s, [wyvern, sven]) = wyvern_and_sven();
    s.hero(sven).at(arena_east(3000));
    let creep = s.spawn_demo_melee_creep(wyvern, Team::Dire, arena_east(450));
    s.hero(wyvern).cast(Ab::ARCTIC_BURN).until_cast();
    s.hero(wyvern).attack(creep).until_hit();
    s.hero(wyvern).stop();
    s.wait_effect(creep, Ef::ARCTIC_BURN_SLOW);
    s.set_unit_hp(creep, 30);
    let low = s.checkpoint();
    s.advance(1.5.s());
    // Control: it still burns.
    s.observe(creep)
        .has_effect(Ef::ARCTIC_BURN_SLOW)
        .assert_true();
    s.observe_damage_since(low, creep)
        .by_ability(Ab::ARCTIC_BURN)
        .assert_gt(0);
}
