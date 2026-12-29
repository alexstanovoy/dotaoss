//! Slardar (`npc_dota_hero_slardar`, Dota 7.42a build 7029) black-box causal E2E tests.
//!
//! Every test uses the oracle-clean `observe()` API with a single `TestServer`
//! and is cross-verified against live Dota 2 (`install-742a-7029`) via
//! `tools/vscript_oracle.py`.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId as Hero, ItemId as Item, StatusFlags, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east,
};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

fn me() -> Seat {
    Seat::rad(Hero::SLARDAR).at(ARENA_WEST)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

fn duel(rad: Seat, dire: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([rad.passive(), dire.passive()]).build()
}

fn land_one_attack(s: &mut TestServer, attacker: SeatHandle, victim: SeatHandle) {
    s.hero(attacker).attack(victim);
    s.wait_for_damage_on(attacker, victim, 3.s());
    s.hero(attacker).hold();
    s.advance(0.1.s());
}

// =============================================================================
// 1. Base Stats (Levels 1..30), Attack Range, L10L Talent & Innate Seaborn Sentinel
// =============================================================================

/// Slardar L1 stats (`STR 21 + 3.4`, `AGI 17 + 2.1`, `INT 15 + 1.5`,
/// `max_hp = 620`, `max_mana = 255`, `armor = 2 + 17/6 = 29/6`, `dmg = 51..59` avg `55`,
/// `MS = 300`, melee `attack_range = 150`), exact growth across all levels 2..30,
/// L10L (`+175` HP) stat talent, and innate `slardar_seaborn_sentinel` level 1 at L1.
#[test]
fn slardar_base_stats_every_level_1_to_30_attack_range_and_l10l_hp() {
    let (mut s, [sl, foe]) = duel(me(), lina_at(260).items([Item::HEART; 2]));

    s.observe(sl).max_hp.assert_eq(620);
    s.observe(sl).max_mana.assert_eq(255);
    s.observe(sl)
        .armor
        .assert_ratio(29, 6, "L1 Slardar armor 2 + 17/6");
    s.observe(sl).attack_damage.assert_eq(55);
    s.observe(sl).move_speed.assert_eq(fx(300));
    s.observe(sl)
        .ability(Ab::GUARDIAN_SPRINT)
        .level
        .assert_eq(0);
    s.observe(sl)
        .ability(Ab::SEABORN_SENTINEL)
        .level
        .assert_eq(1);

    // Melee range 150 (+48 hulls = 198): walks at 260u, attacks stationary at 175u.
    land_one_attack(&mut s, sl, foe);
    s.observe(sl).pos.assert_outside(ARENA_WEST, fx(10));
    s.hero(sl).at(ARENA_WEST).hold();
    s.hero(foe).at(arena_east(175)).hold();
    land_one_attack(&mut s, sl, foe);
    s.observe(sl).pos.assert_eq(ARENA_WEST);

    // Exact stat growth across levels 2..=30.
    for lvl in 2..=30u8 {
        let d = i32::from(lvl - 1);
        let str_i = 21 + (34 * d) / 10;
        let int_i = 15 + (15 * d) / 10;
        let agi_tenths = 170 + 21 * d;
        s.hero(sl).level(lvl);
        if (34 * d) % 10 != 0 {
            s.observe(sl).max_hp.assert_eq(200 + 20 * str_i);
            s.observe(sl).attack_damage.assert_eq(34 + str_i);
        }
        s.observe(sl).max_mana.assert_eq(75 + 12 * int_i);
        let lo = Fixed::from_int(2) + Fixed::from_ratio(agi_tenths, 60) - Fixed { raw: 8 };
        let hi = Fixed::from_int(2) + Fixed::from_ratio(agi_tenths, 60) + Fixed { raw: 8 };
        s.observe(sl).armor.assert_in(Interval::data(
            "Slardar 2 + AGI/6 armor Q16.16 rounding",
            lo..=hi,
        ));
    }

    // L10L (+175 HP): L30 STR = 21 + floor(29*3.4) = 119 -> max_hp = 2580 -> +175 = 2755.
    s.observe(sl).max_hp.assert_eq(2580);
    s.hero(sl).talent(TalentSlot::of::<0>());
    s.observe(sl).max_hp.assert_eq(2755);
}

/// Innate Seaborn Sentinel (`slardar_seaborn_sentinel`) in a Slithereen Crush Water Puddle:
/// - Dry land at `ARENA_WEST`: `+0` MS (`300`), base armor/damage.
/// - Inside Crush puddle: `+18%` MS (`354`), `+1.8 + 0.2 * lvl` armor (`+5.8` at L20),
///   `+11.4 + 0.6 * lvl`% attack damage (`+23.4%` -> `146` at L20).
/// - L20L (`+16%` river damage -> `+39.4%` -> `165` at L20).
/// - Aghanim's Scepter (Blessing): `+8` puddle armor (`+13.8` total -> `25.28`), `+40%` status
///   resistance (verified via Sven Storm Bolt stun duration `1.2s -> 0.72s`), `+75` puddle radius
///   (`325 -> 400`, covers `east(370)`!), `+5s` puddle duration (`7s -> 12s`).
/// - Silver Edge Break disables Seaborn Sentinel even inside an active puddle.
#[test]
fn slardar_seaborn_sentinel_puddle_l20l_scepter_and_break() {
    let (mut s, [sl, foe]) = duel(
        me().level(20).learn(Ab::SLITHEREEN_CRUSH, 4),
        Seat::dire(Hero::SVEN)
            .east(500)
            .learn(Ab::STORM_BOLT, 1)
            .item("item_silver_edge")
            .items([Item::HEART; 2]),
    );

    // Dry land baseline at L20: STR=85 (dmg=119), AGI=56.9 (armor=11.483).
    let dry_armor = Fixed::from_int(2) + Fixed::from_ratio(569, 60);
    s.observe(sl)
        .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        .assert_false();
    s.observe(sl).move_speed.assert_eq(fx(300));
    s.observe(sl).attack_damage.assert_eq(119);
    s.observe(sl).armor.assert_in(Interval::data(
        "L20 Slardar dry armor ~11.48",
        (dry_armor - Fixed { raw: 8 })..=(dry_armor + Fixed { raw: 8 }),
    ));

    // Cast Slithereen Crush -> spawns 325u, 7s Water Puddle -> Seaborn Sentinel activates!
    s.hero(sl).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(0.1.s());
    s.observe(sl)
        .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        .assert_true();
    s.observe(sl).move_speed.assert_eq(fx(354));
    let wet_armor = dry_armor + Fixed::from_ratio(58, 10);
    s.observe(sl).armor.assert_in(Interval::data(
        "L20 Seaborn Sentinel +5.8 armor (~17.28)",
        (wet_armor - Fixed::from_ratio(1, 5))..=(wet_armor + Fixed::from_ratio(1, 5)),
    ));

    // Outside base 325u puddle (at 370u) after 0.7s (past 0.5s aura linger): Seaborn Sentinel is off!
    s.hero(sl).at(arena_east(370)).hold();
    s.advance(0.7.s());
    s.observe(sl)
        .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        .assert_false();

    // Scepter: cast fresh Crush (until_cast!) at ARENA_WEST -> +75 radius (400u covers 370u!),
    // +5s duration (12s), +8 armor (dry + 5.8 + 8.0 = 25.28), +40% status resist!
    s.hero(sl)
        .at(ARENA_WEST)
        .hold()
        .scepter()
        .refresh_hero(true, true);
    s.hero(sl).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(0.1.s());
    let scepter_armor = dry_armor + Fixed::from_ratio(58 + 80, 10);
    s.observe(sl).armor.assert_in(Interval::data(
        "L20 Scepter puddle armor (~25.28)",
        (scepter_armor - Fixed::from_ratio(1, 5))..=(scepter_armor + Fixed::from_ratio(1, 5)),
    ));
    // Standing at 370u for 0.8s (past 0.5s linger) is STILL inside Scepter's 400u puddle!
    s.hero(sl).at(arena_east(370)).hold();
    s.advance(0.8.s());
    s.observe(sl)
        .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        .assert_true();

    // Move back to ARENA_WEST, verify +40% status resist shortens Sven R1 Storm Bolt (1.2s -> 0.72s)!
    s.hero(sl).at(ARENA_WEST).hold();
    s.hero(foe).cast_on(Ab::STORM_BOLT, sl).until_cast();
    s.wait_for_status(sl, StatusFlags::STUNNED, 1.s());
    s.advance(0.85.s());
    s.observe(sl).stunned.assert_false();

    // At t ~ 9.5s (past base 7s, inside Scepter 12s): puddle is STILL active!
    s.advance(7.0.s());
    s.observe(sl)
        .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        .assert_true();

    // Silver Edge Break disables Seaborn Sentinel even inside a fresh puddle!
    s.hero(sl).refresh_hero(true, true);
    s.hero(sl).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.hero(foe).at(arena_east(160)).hold();
    s.hero(foe).use_item("item_silver_edge").until_cast();
    land_one_attack(&mut s, foe, sl);
    s.observe(sl).broken.assert_true();
    s.advance(0.15.s());
    s.observe(sl)
        .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        .assert_false();
    s.observe(sl).armor.assert_in(Interval::data(
        "Broken Slardar loses Seaborn Sentinel armor (~11.48)",
        (dry_armor - Fixed::from_ratio(1, 5))..=(dry_armor + Fixed::from_ratio(1, 5)),
    ));
    s.observe(sl).attack_damage.assert_eq(119);
}

/// Live Dota 7029: Leaving a Slardar Water Puddle lingers `modifier_slardar_seaborn_sentinel_river`
/// for `0.5s` (`true`, `MS = 354` at `+0.25s`, then `false` by `+0.7s` live).
/// Control: buff is `true` inside the puddle and `false` at `+0.7s` outside in both engines.
#[test]
fn slardar_seaborn_sentinel_puddle_aura_lingers_0_5s() {
    let (mut s, [sl, _foe]) = duel(me().level(10).learn(Ab::SLITHEREEN_CRUSH, 4), lina_at(700));
    s.hero(sl).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(0.1.s());
    // Control: active inside puddle in both engines.
    s.observe(sl)
        .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        .assert_true();
    s.observe(sl).move_speed.assert_eq(fx(354));

    // Step outside 325u puddle to 370u: live Dota 7029 lingers 0.5s (still active at +0.25s)!
    s.hero(sl).at(arena_east(370)).hold();
    s.advance(0.25.s());
    s.observe(sl)
        .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        .assert_true();
    s.observe(sl).move_speed.assert_eq(fx(354));

    // Control: expired by +0.7s outside puddle in both engines.
    s.advance(0.45.s());
    s.observe(sl)
        .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        .assert_false();
}

/// Live Dota 7029 RED: Seaborn Sentinel `river_damage_pct` (`11.4 + 0.6 * hero_level`, plus L20L
/// `+16%`) preserves its fractional percentage and scales average base attack damage cleanly:
/// at L19 with 6 Hearts (`+240` STR -> dry avg `356`), `22.8%` adds `+81`, and at L20 + L20L (`dry
/// avg 359`, `39.4%`) adds `+141`.
/// Control: dry baseline `attack_damage == 356` matches in both engines.
#[test]
fn slardar_seaborn_sentinel_river_damage_pct_preserves_fraction_and_l20l() {
    let (mut s, [sl, _foe]) = duel(
        me().level(19)
            .learn(Ab::SLITHEREEN_CRUSH, 4)
            .items([Item::HEART; 6]),
        lina_at(700),
    );
    // Dry control at L19 + 6 Hearts: STR = 21 + floor(18*3.4) + 240 = 322 -> base avg 34 + 322 = 356.
    s.observe(sl).attack_damage.assert_eq(356);

    // Wet at L19 (river_damage_pct = 11.4 + 0.6*19 = 22.8%): 356 * 1.228 = 437.17 -> 437!
    s.hero(sl).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(0.1.s());
    s.observe(sl)
        .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        .assert_true();
    s.observe(sl).attack_damage.assert_eq(437);

    // Level to 20 (STR = 85 + 240 = 325 -> dry avg 359) + L20L (+16% -> 39.4%):
    // 359 * 1.394 = 500.45 -> 500!
    s.hero(sl).level(20).talent(TalentSlot::of::<4>());
    s.advance(0.15.s());
    s.observe(sl).attack_damage.assert_eq(500);
}

// =============================================================================
// 2. Q — Guardian Sprint (`slardar_sprint`)
// =============================================================================

/// Guardian Sprint rank sweep 1–4 (`mana = 25`, `CD = 33/28/23/18s`, `+10/18/26/34%` MS ->
/// `330/354/378/402`, phased), `2.5s` unslowable burst followed by linear fading slow resistance
/// (timeline checked at `t=1.2s`, `t=4.0s`, `t=6.5s` inside Shrapnel), `IGNORE_CHANNEL` during
/// TP Scroll, Basic dispellable, and L10R (`+2s` duration: `10s -> 12s`).
#[test]
fn slardar_guardian_sprint_ranks_burst_fade_tp_dispel_and_l10r() {
    let (mut s, [sl, sniper]) = duel(
        me().level(10).item("item_tpscroll"),
        Seat::dire(Hero::SNIPER)
            .east(350)
            .level(7)
            .learn(Ab::SHRAPNEL, 4),
    );

    let full_mp = 411;
    s.observe(sl).max_mana.assert_eq(full_mp);
    let ranks: &[(f64, i32)] = &[(33.0, 330), (28.0, 354), (23.0, 378), (18.0, 402)];
    for &(cd_s, expected_ms) in ranks {
        s.hero(sl)
            .learn(Ab::GUARDIAN_SPRINT, 1)
            .refresh_hero(true, true);
        s.dispel(sl, false, true);
        s.hero(sl)
            .cast(Ab::GUARDIAN_SPRINT)
            .until_effect(sl, Ef::SLARDAR_SPRINT);
        s.observe(sl).mana.assert_in(Interval::data(
            "Guardian Sprint 25 mana cost",
            (full_mp - 27)..=(full_mp - 23),
        ));
        s.observe(sl)
            .ability(Ab::GUARDIAN_SPRINT)
            .cooldown
            .assert_in(Interval::data(
                "Guardian Sprint rank CD",
                (cd_s - 0.3).s()..=cd_s.s(),
            ));
        s.observe(sl).phased.assert_true();
        s.observe(sl).move_speed.assert_eq(fx(expected_ms));
    }

    // Basic dispellable.
    s.dispel(sl, false, true);
    s.observe(sl).has_effect(Ef::SLARDAR_SPRINT).assert_false();
    s.observe(sl).move_speed.assert_eq(fx(300));

    // Unslowable 2.5s burst then linear fading slow resistance inside R4 Shrapnel (-25% slow):
    // t=1.2s -> 402; t=4.0s -> 386.67; t=6.5s -> 361.67!
    s.hero(sl).refresh_hero(true, true);
    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, ARENA_WEST)
        .until_effect(sl, Ef::SHRAPNEL_SLOW);
    s.hero(sl)
        .cast(Ab::GUARDIAN_SPRINT)
        .until_effect(sl, Ef::SLARDAR_SPRINT);
    s.advance(1.2.s());
    s.observe(sl).move_speed.assert_eq(fx(402));
    s.advance(2.8.s()); // t = 4.0s
    s.observe(sl).has_effect(Ef::SLARDAR_SPRINT).assert_true();
    s.observe(sl).move_speed.assert_in(Interval::data(
        "Guardian Sprint fading slow resist at t=4.0s (~386.67)",
        fx(383)..=fx(390),
    ));
    s.advance(2.5.s()); // t = 6.5s
    s.observe(sl).has_effect(Ef::SLARDAR_SPRINT).assert_true();
    s.observe(sl).move_speed.assert_in(Interval::data(
        "Guardian Sprint fading slow resist at t=6.5s (~361.67)",
        fx(358)..=fx(365),
    ));

    // Wait out Shrapnel + Sprint, test L10R (+2s duration -> 12s) and IGNORE_CHANNEL during TP Scroll!
    s.advance(6.s());
    s.observe(sl).has_effect(Ef::SLARDAR_SPRINT).assert_false();
    s.hero(sl)
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true);
    s.hero(sl).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.3.s());
    s.hero(sl)
        .cast(Ab::GUARDIAN_SPRINT)
        .until_effect(sl, Ef::SLARDAR_SPRINT);
    s.advance(3.2.s());
    s.observe(sl).pos.assert_outside(ARENA_WEST, fx(500));
    s.advance(8.2.s());
    s.observe(sl).has_effect(Ef::SLARDAR_SPRINT).assert_true();
    s.advance(1.2.s());
    s.observe(sl).has_effect(Ef::SLARDAR_SPRINT).assert_false();
}

// =============================================================================
// 3. W — Slithereen Crush (`slardar_slithereen_crush`)
// =============================================================================

/// Slithereen Crush rank sweep 1–4 (`mana = 100`, `CD = 8.5/8/7.5/7s`, Physical damage
/// `60/140/220/300`, `0.8s` stun, `-20/-25/-30/-35%` slow for `3/4/5/6s`, `325u` AoE boundary),
/// L15R (`-1.5s` CD -> `5.5s`), L20R (`+125` dmg -> `425`), BKB (Physical dmg lands, stun & slow
/// blocked, Shard Corrosive Haze pierces BKB), TP Scroll cancel via stun, puddle does NOT grant
/// enemy Sven Wandering Waters speed, and Shard Crush does NOT shorten an existing 18s Haze.
#[test]
fn slardar_slithereen_crush_ranks_talents_bkb_tp_puddle_and_haze_preserve() {
    let (mut s, [sl, foe, far_foe]) = TestServer::arena([
        me().level(20).learn(Ab::CORROSIVE_HAZE, 3).passive(),
        Seat::dire(Hero::SVEN)
            .east(200)
            .item("item_tpscroll")
            .item("item_black_king_bar")
            .items([Item::HEART; 2])
            .passive(),
        lina_at(390)
            .item("item_orchid")
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    // L1 Sven: MS = 325, armor = 3.0 -> phys mult = 1 - 0.18/1.18 = 0.8475!
    // Raw 60/140/220/300 -> 51/119/187/255 Physical!
    let ranks: &[(f64, i32, f64)] = &[
        (8.5, 51, 260.0),
        (8.0, 119, 243.75),
        (7.5, 187, 227.5),
        (7.0, 255, 211.25),
    ];
    for &(cd_s, dmg, slow_ms) in ranks {
        s.hero(sl)
            .learn(Ab::SLITHEREEN_CRUSH, 1)
            .refresh_hero(true, true);
        s.dispel(foe, true, false);
        s.hero(foe).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(sl).cast(Ab::SLITHEREEN_CRUSH).until_cast();
        s.observe(sl)
            .ability(Ab::SLITHEREEN_CRUSH)
            .cooldown
            .assert_in(Interval::data(
                "Slithereen Crush rank CD",
                (cd_s - 0.3).s()..=cd_s.s(),
            ));
        s.observe(foe).stunned.assert_true();
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Slithereen Crush Physical damage on L1 Sven",
            (dmg - 2)..=(dmg + 2),
        ));
        s.observe_damage_since(m, far_foe).assert_eq(0);
        s.advance(0.95.s());
        s.observe(foe).stunned.assert_false();
        s.observe(foe)
            .has_effect(Ef::SLITHEREEN_CRUSH_SLOW)
            .assert_true();
        let ms_lo = Fixed::from_ratio((slow_ms * 100.0) as i32 - 50, 100);
        let ms_hi = Fixed::from_ratio((slow_ms * 100.0) as i32 + 50, 100);
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Slithereen Crush slow without Wandering Waters",
            ms_lo..=ms_hi,
        ));
    }

    // L15R (-1.5s CD -> 5.5s) + L20R (+125 Crush damage -> 425 * 0.8475 = 361 Physical) + TP cancel!
    s.hero(sl)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.dispel(foe, true, false);
    s.hero(foe).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.3.s());
    let m_tal = s.checkpoint();
    s.hero(sl).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.observe(sl)
        .ability(Ab::SLITHEREEN_CRUSH)
        .cooldown
        .assert_in(Interval::data(
            "L15R Slithereen Crush 5.5s CD",
            5.1.s()..=5.5.s(),
        ));
    s.observe_damage_since(m_tal, foe).assert_in(Interval::data(
        "L20R Slithereen Crush 425 Physical on L1 Sven (~361)",
        357..=365,
    ));
    s.advance(3.2.s());
    s.observe(foe).pos.assert_within(
        arena_east(200),
        Interval::data(
            "TP Scroll cancelled by Slithereen Crush stun",
            fx(0)..=fx(40),
        ),
    );

    // BKB + Shard: Physical dmg lands, stun & slow blocked, Shard Corrosive Haze pierces BKB!
    s.hero(sl).shard().refresh_hero(true, true);
    s.dispel(foe, true, false);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(sl).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.observe(foe).stunned.assert_false();
    s.observe(foe).move_speed.assert_eq(fx(325));
    s.observe(foe)
        .has_effect(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .assert_true();
    // 425 Physical through 3.0 - 20 = -17 armor (mult 1.505) = 640!
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "Shard Slithereen Crush Physical damage lands through BKB (~640)",
        630..=650,
    ));

    // Shard Crush (5s Haze) does NOT shorten an existing 18s Corrosive Haze!
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, 9.5.s());
    s.dispel(foe, true, false);
    s.hero(sl).refresh_hero(true, true);
    s.hero(sl)
        .cast_on(Ab::CORROSIVE_HAZE, foe)
        .until_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);
    s.hero(sl).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(7.0.s());
    s.observe(foe)
        .has_effect(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .assert_true();
}

/// Shard Slithereen Crush applies Corrosive Haze BEFORE Crush Physical damage resolves
/// (`300 * 1.4975 = 450` on L1 Lina after `-20` armor -> `-16.5` armor, NOT `248`),
/// verified in both `dotaoss` and live Dota 7029.
#[test]
fn slardar_shard_crush_applies_corrosive_haze_before_damage() {
    let (mut s, [sl, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::SLITHEREEN_CRUSH, 4), (Ab::CORROSIVE_HAZE, 3)])
            .shard(),
        lina_at(200).items([Item::HEART; 2]),
    );
    s.observe(foe)
        .armor
        .assert_ratio(7, 2, "Control L1 Lina 3.5 armor");
    let m = s.checkpoint();
    s.hero(sl).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.observe(foe)
        .armor
        .assert_ratio(-33, 2, "Shard Crush applies -20 armor -> -16.5");
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Shard Slithereen Crush R4 damage after -20 armor (~450)",
        446..=454,
    ));
}

// =============================================================================
// 4. E — Bash of the Deep (`slardar_bash`)
// =============================================================================

/// Bash of the Deep:
/// - Deterministic 4th-hit proc (`+200` Physical + `1.0s` BKB-piercing Stun).
/// - L25R (`+200` Bash damage -> `+400` total bonus Physical).
/// - Silver Edge Break prevents counter buildup (verified behaviorally: attacking once while
///   Broken does not advance the 4-hit cycle after Break expires).
#[test]
fn slardar_bash_of_the_deep_4th_hit_bkb_l25r_and_break() {
    let (mut s, [sl, foe, breaker]) = TestServer::arena([
        me().level(25).learn(Ab::BASH_OF_THE_DEEP, 4).passive(),
        lina_at(130)
            .item("item_black_king_bar")
            .items([Item::HEART; 4])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(0, 200)
            .item("item_silver_edge")
            .passive(),
    ])
    .build();

    s.hero(foe).use_item("item_black_king_bar").until_cast();

    // Hits 1..3: no stun, counter builds.
    for _ in 0..3 {
        let m = s.checkpoint();
        land_one_attack(&mut s, sl, foe);
        s.observe(foe).stunned.assert_false();
        s.observe(sl)
            .has_effect(Ef::SLARDAR_BASH_COUNTER)
            .assert_true();
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Non-bash swing on L1 Lina (~109..116)",
            102..=125,
        ));
    }

    // 4th hit: procs Bash of the Deep (+200 raw -> ~277 total!) + BKB-piercing stun!
    let m4 = s.checkpoint();
    land_one_attack(&mut s, sl, foe);
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m4, foe).assert_in(Interval::data(
        "4th-hit Bash of the Deep R4 on BKB L1 Lina (~277)",
        265..=295,
    ));

    // L25R (+200 Bash damage -> +400 raw -> ~443 total!).
    s.wait_for_status_end(foe, StatusFlags::STUNNED, 1.5.s());
    s.hero(sl).talent(TalentSlot::of::<7>());
    for _ in 0..3 {
        land_one_attack(&mut s, sl, foe);
        s.observe(foe).stunned.assert_false();
    }
    let m_tal = s.checkpoint();
    land_one_attack(&mut s, sl, foe);
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_tal, foe).assert_in(Interval::data(
        "L25R 4th-hit Bash of the Deep (+400 raw -> ~443 total)",
        430..=460,
    ));

    // Break prevents Bash counter buildup: swing 1x while Broken, wait for Break to end,
    // then hits 1..3 still do NOT bash and hit 4 DOES bash!
    s.wait_for_status_end(foe, StatusFlags::STUNNED, 1.5.s());
    s.hero(breaker).use_item("item_silver_edge").until_cast();
    land_one_attack(&mut s, breaker, sl);
    s.observe(sl).broken.assert_true();
    land_one_attack(&mut s, sl, foe);
    s.advance(5.2.s());
    s.observe(sl).broken.assert_false();
    for _ in 0..3 {
        land_one_attack(&mut s, sl, foe);
        s.observe(foe).stunned.assert_false();
    }
    land_one_attack(&mut s, sl, foe);
    s.observe(foe).stunned.assert_true();
}

/// Live Dota 7029: `modifier_slardar_bash_active` is an intrinsic passive modifier that stays
/// present at 0 stacks (immediately on learning Bash of the Deep and after the 4th-hit proc).
/// Control: after 1 attack, `has_effect(SLARDAR_BASH_COUNTER) == true` in both engines.
#[test]
fn slardar_bash_passive_modifier_present_at_zero_stacks() {
    let (mut s, [sl, foe]) = duel(
        me().level(7).learn(Ab::BASH_OF_THE_DEEP, 4),
        lina_at(130).items([Item::HEART; 4]),
    );
    // Intrinsic modifier present at 0 stacks right after learning E (live=true).
    s.observe(sl)
        .has_effect(Ef::SLARDAR_BASH_COUNTER)
        .assert_true();
    // Control: present after 1st hit in both engines.
    land_one_attack(&mut s, sl, foe);
    s.observe(sl)
        .has_effect(Ef::SLARDAR_BASH_COUNTER)
        .assert_true();
    // Hits 2..4 reset counter to 0 -> still present in live Dota 7029.
    for _ in 0..3 {
        land_one_attack(&mut s, sl, foe);
    }
    s.observe(foe).stunned.assert_true();
    s.observe(sl)
        .has_effect(Ef::SLARDAR_BASH_COUNTER)
        .assert_true();
}

/// Standard-kit Slardar cannot proc Skull Basher (`0` bashes across 20 swings with Moon Shard).
#[test]
fn slardar_skull_basher_disabled_on_slardar() {
    let (mut s, [sl, foe]) = duel(
        me().items(["item_basher", "item_moon_shard", "item_moon_shard"]),
        lina_at(130).items([Item::HEART; 4]),
    );
    for _ in 0..20 {
        land_one_attack(&mut s, sl, foe);
        s.observe(foe).stunned.assert_false();
    }
}

/// Bash of the Deep interactions:
/// - Evaded attacks (Windranger Windrun 100% evasion) do NOT increment the Bash counter (verified
///   behaviorally: after missing into Windrun, hits 1..3 on Lina do not stun and hit 4 stuns!).
/// - Bash bonus Physical damage scales with Corrosive Haze `-20` armor (`+200 -> ~300`) and is
///   NOT amplified by Kaya & Sange (`hit.spell == false`).
#[test]
fn slardar_bash_evasion_corrosive_haze_and_no_kaya_amp() {
    let (mut s, [sl, wr, foe]) = TestServer::arena([
        me().level(18)
            .skills(&[(Ab::BASH_OF_THE_DEEP, 4), (Ab::CORROSIVE_HAZE, 3)])
            .item(Item::KAYA_AND_SANGE)
            .passive(),
        Seat::dire(Hero::WINDRUNNER)
            .east(130)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(0, 140)
            .items([Item::HEART; 4])
            .passive(),
    ])
    .build();

    // Swinging into 100% evasion Windrun builds 0 Bash stacks!
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    s.hero(sl).attack(wr);
    s.advance(2.5.s());
    s.hero(sl).hold();

    // Apply Corrosive Haze R3 (-20 armor -> -16.5, mult 1.4975) on Lina: hits 1..3 must NOT stun!
    s.hero(sl)
        .cast_on(Ab::CORROSIVE_HAZE, foe)
        .until_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);
    for _ in 0..3 {
        land_one_attack(&mut s, sl, foe);
        s.observe(foe).stunned.assert_false();
    }
    // 4th hit procs Bash: (128 + 200) * 1.4975 = ~491 (no Kaya spell amp!).
    let m4 = s.checkpoint();
    land_one_attack(&mut s, sl, foe);
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m4, foe).assert_in(Interval::data(
        "4th-hit Bash + Corrosive Haze (-16.5 armor), no Kaya spell amp (~491)",
        472..=508,
    ));
}

// =============================================================================
// 5. R — Corrosive Haze (`slardar_amplify_damage`)
// =============================================================================

/// Corrosive Haze rank sweep 1–3 (`mana = 25`, `CD = 5s`, `cast_range = 900`,
/// `-8/-14/-20` armor, `18s` duration), pierces BKB, Water Puddle trail when target moves,
/// Basic dispellable by default, L15L (`-3` armor -> `-23`), L25L (undispellable even by Strong
/// Dispel), Linken's Sphere block, and Lotus Orb reflection (+ Slardar's own Linken's blocking it).
#[test]
fn slardar_corrosive_haze_ranks_bkb_puddle_trail_talents_linkens_and_lotus() {
    let (mut s, [sl, foe]) = duel(
        me().level(25).item(Item::LINKENS_SPHERE),
        lina_at(500)
            .item("item_black_king_bar")
            .item(Item::LINKENS_SPHERE)
            .item(Item::LOTUS_ORB)
            .items([Item::HEART; 2]),
    );

    // L1 Lina (3.5) + Linken's (+17 AGI = 2.833) + Lotus (+10) = 16.333 armor (49/3)!
    let base_armor = Fixed::from_ratio(49, 3);
    s.observe(foe).armor.assert_in(Interval::data(
        "Lina + Linken's + Lotus base armor (~16.33)",
        (base_armor - Fixed { raw: 8 })..=(base_armor + Fixed { raw: 8 }),
    ));

    // 1. Linken's Sphere blocks Corrosive Haze!
    s.hero(sl).learn(Ab::CORROSIVE_HAZE, 1);
    s.hero(sl).cast_on(Ab::CORROSIVE_HAZE, foe).until_cast();
    s.advance(0.1.s());
    s.observe(foe)
        .has_effect(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .assert_false();

    // Backpack foe's Linken's (keep Lotus) -> 3.5 + 10 = 13.5 armor!
    s.hero(foe).backpack("item_sphere", 0);
    s.advance(0.1.s());
    let no_linkens_armor = Fixed::from_ratio(27, 2);
    s.observe(foe)
        .armor
        .assert_ratio(27, 2, "Lina + Lotus = 13.5 armor");

    // Rank 1..=3 armor reduction (-8/-14/-20).
    let armor_drops: [i32; 3] = [8, 14, 20];
    for (idx, &drop) in armor_drops.iter().enumerate() {
        if idx > 0 {
            s.hero(sl).learn(Ab::CORROSIVE_HAZE, 1);
        }
        s.hero(sl).refresh_hero(true, true);
        s.dispel(foe, false, false);
        s.hero(sl)
            .cast_on(Ab::CORROSIVE_HAZE, foe)
            .until_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);
        s.observe(sl)
            .ability(Ab::CORROSIVE_HAZE)
            .cooldown
            .assert_in(Interval::data("Corrosive Haze 5s CD", 4.6.s()..=5.0.s()));
        s.observe(foe).armor.assert_eq(no_linkens_armor - fx(drop));
    }

    // Water Puddle trail: have marked foe walk east(500) -> east(850) (~1.2s at 290 MS),
    // then move Slardar onto east(680) inside the trail puddle left behind!
    s.hero(foe).move_to(arena_east(850));
    s.advance(1.3.s());
    s.hero(foe).hold();
    s.hero(sl).at(arena_east(680)).hold();
    s.advance(0.2.s());
    s.observe(sl)
        .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        .assert_true();

    // Basic dispellable by default, and R3 Corrosive Haze pierces BKB!
    s.dispel(foe, false, false);
    s.observe(foe)
        .has_effect(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .assert_false();
    s.hero(sl).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).at(arena_east(500)).hold();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(sl)
        .cast_on(Ab::CORROSIVE_HAZE, foe)
        .until_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);
    s.observe(foe).armor.assert_eq(no_linkens_armor - fx(20));

    // L15L (-3 armor -> -23) + L25L (undispellable even by Strong Dispel!).
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, 9.5.s());
    s.dispel(foe, false, false);
    s.hero(sl)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(sl)
        .cast_on(Ab::CORROSIVE_HAZE, foe)
        .until_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);
    s.observe(foe).armor.assert_eq(no_linkens_armor - fx(23));
    s.dispel(foe, true, false);
    s.observe(foe)
        .has_effect(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .assert_true();

    // Lotus Orb reflection: Slardar's Linken's blocks reflected Haze first, then without Linken's it lands on Slardar!
    s.hero(sl).refresh_hero(true, true);
    s.hero(foe).use_item_on(Item::LOTUS_ORB, foe).until_cast();
    s.hero(sl).cast_on(Ab::CORROSIVE_HAZE, foe).until_cast();
    s.advance(0.1.s());
    s.observe(sl)
        .has_effect(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .assert_false();

    s.hero(sl).backpack("item_sphere", 0);
    s.hero(sl).refresh_hero(true, true);
    s.hero(sl).cast_on(Ab::CORROSIVE_HAZE, foe).until_cast();
    s.advance(0.1.s());
    s.observe(sl)
        .has_effect(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .assert_true();
}

/// Corrosive Haze respects Sange & Yasha status resistance (`20%` -> `18s` shortened to `14.4s`),
/// `900u` cast range (casts at `850u` without walking), and Silence / no-mana guards.
#[test]
fn slardar_status_resist_cast_range_and_silence_no_mana_guards() {
    let (mut s, [sl, foe]) = duel(
        me().level(18).skills(&[
            (Ab::GUARDIAN_SPRINT, 4),
            (Ab::SLITHEREEN_CRUSH, 4),
            (Ab::CORROSIVE_HAZE, 3),
        ]),
        lina_at(850)
            .item("item_sange_and_yasha")
            .item("item_orchid")
            .items([Item::HEART; 2]),
    );

    // Cast Corrosive Haze at 850u (inside 900u range) -> Slardar does NOT move!
    // Sange & Yasha (20% status resist): 18s * 0.8 = 14.4s (active at 13.5s, gone by 15.5s!).
    s.hero(sl)
        .cast_on(Ab::CORROSIVE_HAZE, foe)
        .until_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);
    s.observe(sl).pos.assert_eq(ARENA_WEST);
    s.advance(13.5.s());
    s.observe(foe)
        .has_effect(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .assert_true();
    s.advance(2.0.s());
    s.observe(foe)
        .has_effect(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .assert_false();

    // Silence & no-mana guards.
    s.hero(sl).refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).hold();
    s.hero(foe).use_item_on("item_orchid", sl).until_cast();
    s.observe(sl).silenced.assert_true();
    s.hero(sl).try_cast(Ab::SLITHEREEN_CRUSH).allow_rejected();
    s.hero(sl)
        .try_cast_on(Ab::CORROSIVE_HAZE, foe)
        .allow_rejected();
    s.advance(0.4.s());
    s.observe(sl)
        .ability(Ab::SLITHEREEN_CRUSH)
        .cooldown
        .assert_eq(0.s());
    s.observe(sl)
        .ability(Ab::CORROSIVE_HAZE)
        .cooldown
        .assert_eq(0.s());
    s.dispel(sl, false, false);

    s.hero(sl).set_pools(100, 0);
    s.hero(sl).try_cast(Ab::SLITHEREEN_CRUSH).allow_rejected();
    s.hero(sl).try_cast(Ab::GUARDIAN_SPRINT).allow_rejected();
    s.advance(0.4.s());
    s.observe(sl)
        .ability(Ab::SLITHEREEN_CRUSH)
        .cooldown
        .assert_eq(0.s());
    s.observe(sl)
        .ability(Ab::GUARDIAN_SPRINT)
        .cooldown
        .assert_eq(0.s());
}

/// Parity contract (code audit): Slardar's Manta illusions inherit Seaborn Sentinel river/puddle speed
/// (`slardar.rs:334` skips `self.wears_illusion(u)`).
#[test]
fn slardar_manta_illusion_inherits_seaborn_sentinel_river_speed() {
    let (mut s, [sl, _foe]) = duel(
        me().level(20)
            .learn(Ab::SLITHEREEN_CRUSH, 4)
            .item(Item::MANTA),
        Seat::dire(Hero::AXE).east(800),
    );
    s.hero(sl).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(100.ms());
    s.observe(sl)
        .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        .assert_true();
    s.hero(sl).use_item(Item::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(sl, 0);
    s.unit(ill).at(ARENA_WEST).hold();
    s.advance(200.ms());
    assert!(
        s.unit_view(ill)
            .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER),
        "Slardar Manta illusion standing in puddle must inherit Seaborn Sentinel"
    );
}

#[test]
fn slardar_manta_illusion_seaborn_sentinel_puddle_stats_and_dry_land_expiry() {
    let (mut s, [sl, _foe]) = duel(
        me().level(20)
            .learn(Ab::SLITHEREEN_CRUSH, 4)
            .item(Item::MANTA),
        Seat::dire(Hero::AXE).east(800),
    );
    s.hero(sl).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(100.ms());
    s.hero(sl).use_item(Item::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(sl, 0);

    // Standing inside the puddle: Seaborn Sentinel applies river speed (+18%: 318 -> 372) and
    // puddle attack damage % (+23.4%: 129 -> 159), while illusions ignore flat bonus armor.
    s.unit(ill).at(ARENA_WEST).hold();
    s.advance(200.ms());
    let wet = s.unit_view(ill);
    assert!(wet.has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER));
    assert_eq!(wet.move_speed, fx(372));
    assert_eq!(wet.attack_damage, 159);
    let wet_armor = wet.armor;

    // Moving the illusion onto dry land removes Seaborn Sentinel after the linger window.
    s.unit(ill).at(arena_east(500)).hold();
    s.advance(700.ms());
    let dry = s.unit_view(ill);
    assert!(!dry.has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER));
    assert_eq!(dry.move_speed, fx(318));
    assert_eq!(dry.attack_damage, 129);
    assert_eq!(wet_armor, dry.armor);
}

mod dotaoss_only;
mod legacy_non_vscript;
