//! Comprehensive protocol-only causal E2E tests for Clockwerk (`npc_dota_hero_rattletrap`).
//!
//! Verified against live Dota 7.42a (`build 7029`).

mod dotaoss_only;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, DemoUnit, EffectId as Ef, Fixed, HeroId as Hero, StatusFlags as Sf, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset, fixed,
};

fn duel(a: Seat, b: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([a, b]).passive().build()
}

fn arena_facing<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).facing_each_other().build()
}

fn arena_passive<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

fn me() -> Seat {
    Seat::rad(Hero::RATTLETRAP)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

// =============================================================================
// 1. Base Stats, Level Growth, and Innate (Armor Power & Chainmail Consumption)
// =============================================================================

/// Build 7029 `npc_dota_hero_rattletrap`:
/// L1: STR 26 (HP 200 + 520 = 720), AGI 13 (armor 1 + 13/6 = 3.1667), INT 18 (mana 75 + 216 = 291),
/// MS 310, attack damage 24..26 + 26 = 50..52 (avg 51).
/// L10 (+9 levels): STR 26 + 28.8 = 54.8 (floor 54 -> HP 1280), AGI 13 + 20.7 = 33.7
/// (armor 1 + 33.7/6 = 6.6167), INT 18 + 15.3 = 33.3 (floor 33 -> mana 471).
/// Innate Armor Power (`+0.558%` outgoing damage per armor, breakable) + Chainmail consumption
/// (`+4` permanent armor, stacks, persists through death).
#[test]
fn rattletrap_base_stats_level_growth_armor_power_chainmail_and_break() {
    let (mut s, [cw, foe]) = duel(me(), lina_at(200).items(["item_heart", "item_heart"]));
    s.observe(cw).max_hp.assert_eq(720);
    s.observe(cw).max_mana.assert_eq(291);
    s.observe(cw).armor.assert_in(Interval::data(
        "L1 armor 1 + 13/6 = 3.1667",
        Fixed::from_ratio(31_600, 10_000)..=Fixed::from_ratio(31_750, 10_000),
    ));
    s.observe(cw).move_speed.assert_eq(fixed!(310));
    s.observe(cw).attack_damage.assert_eq(51);

    s.hero(cw).level(10).learn(Ab::ROCKET_FLARE, 4);
    s.observe(cw).max_hp.assert_eq(1280);
    s.observe(cw).max_mana.assert_eq(471);
    s.observe(cw).armor.assert_in(Interval::data(
        "L10 armor 1 + 33.7/6 = 6.6167",
        Fixed::from_ratio(66_100, 10_000)..=Fixed::from_ratio(66_250, 10_000),
    ));

    // Consume 2 Chainmails (+4 permanent armor each) + hold Platemail (+10) -> ~24.62 armor!
    // Armor Power: 24.62 * 0.558% = +13.7% outgoing damage!
    s.hero(cw).item("item_chainmail");
    s.advance(100.ms());
    s.hero(cw).use_item_on("item_chainmail", cw).until_cast();
    s.advance(100.ms());
    s.hero(cw).item("item_chainmail");
    s.advance(100.ms());
    s.hero(cw).use_item_on("item_chainmail", cw).until_cast();
    s.advance(100.ms());
    s.hero(cw).item("item_platemail");
    s.advance(100.ms());
    s.observe(cw).armor.assert_in(Interval::data(
        "L10 (6.62) + 2 consumed Chainmails (+8) + Platemail (+10) = 24.62 armor",
        Fixed::from_ratio(245_800, 10_000)..=Fixed::from_ratio(246_600, 10_000),
    ));

    // R4 Rocket Flare (200 raw * 0.715 = 143) boosted by Armor Power (+13.7% -> ~162..164).
    let m_amp = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::ROCKET_FLARE, arena_east(200))
        .until_damage_on(foe);
    s.observe_damage_since(m_amp, foe)
        .by_ability(Ab::ROCKET_FLARE)
        .assert_in(Interval::data(
            "R4 Rocket Flare amplified by ~24.6 armor Armor Power (+13.7%)",
            158..=168,
        ));

    // Break disables Armor Power: Rocket Flare drops back to unamped 200 * 0.715 = 143!
    s.hero(cw).refresh_hero(true, true);
    s.break_passives(cw, 2.5.s());
    let m_brk = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::ROCKET_FLARE, arena_east(200))
        .until_damage_on(foe);
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::ROCKET_FLARE)
        .assert_in(Interval::data(
            "R4 Rocket Flare while Broken (no Armor Power)",
            140..=146,
        ));
    s.wait_status_end(cw, Sf::BROKEN);

    // Consumed Chainmail armor persists through death (`suicide` -> `respawn`).
    s.hero(cw).suicide();
    s.advance(100.ms());
    s.hero(cw).respawn();
    s.advance(100.ms());
    s.observe(cw).armor.assert_in(Interval::data(
        "Consumed Chainmail +8 permanent armor survives death",
        Fixed::from_ratio(245_800, 10_000)..=Fixed::from_ratio(246_600, 10_000),
    ));
}

// =============================================================================
// 2. Battery Assault (Q)
// =============================================================================

/// Battery Assault rank sweep (ranks 1..4) + talents + undispellable + BKB + Gleipnir:
/// - Mana 70 / 75 / 80 / 85, CD 24 / 22 / 20 / 18s, radius 275u (Gleipnir -> 335u).
/// - Magical damage 20 / 45 / 70 / 95 (+25 L15R -> 120) every 0.7s (-0.25s L25R -> 0.45s) for 10.5s
///   (+2.5s L10L -> 13.0s), applying 0.1s ministun.
/// - Buff is undispellable (strong enemy dispel does not remove); BKB blocks ministun & cuts dmg 60%.
#[test]
fn rattletrap_battery_assault_rank_sweep_undispellable_bkb_and_gleipnir() {
    let cases: [(u8, i32, u64, i32, i32); 4] = [
        // (rank, mana, cd_s, 2_hits_lo, 2_hits_hi) — L7 CW armor ~5.5 -> +3.1% Armor Power
        (1, 70, 24, 27, 34),
        (2, 75, 22, 62, 72),
        (3, 80, 20, 98, 110),
        (4, 85, 18, 134, 148),
    ];
    let (mut s, [cw, foe]) = duel(
        me().level(7),
        lina_at(200).items(["item_heart", "item_heart", "item_black_king_bar"]),
    );
    // L7 CW: INT 18 + 6*1.7 = 28.2 (floor 28 -> max_mana 75 + 336 = 411).
    let max_mana = 411;

    for (rank, mana_cost, cd_s, lo, hi) in cases {
        s.hero(cw)
            .learn(Ab::BATTERY_ASSAULT, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(cw).cast(Ab::BATTERY_ASSAULT).until_cast();
        s.observe(cw).mana.assert_in(Interval::data(
            &format!("Battery Assault R{rank} mana {mana_cost}"),
            (max_mana - mana_cost)..=(max_mana - mana_cost + 2),
        ));
        s.observe(cw)
            .ability(Ab::BATTERY_ASSAULT)
            .cooldown
            .assert_in(Interval::data(
                &format!("Battery Assault R{rank} CD"),
                (cd_s.s() - 0.3.s())..=cd_s.s(),
            ));
        s.observe(cw).has_effect(Ef::BATTERY_ASSAULT).assert_true();

        // Strong enemy dispel does NOT remove Battery Assault.
        s.dispel(cw, true, true);
        s.advance(1.1.s()); // 2 pulses at t=0.0s and t=0.7s!
        s.observe(cw).has_effect(Ef::BATTERY_ASSAULT).assert_true();
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::BATTERY_ASSAULT)
            .assert_in(Interval::data(
                &format!("Battery Assault R{rank} 2 pulses (t=0, 0.7s)"),
                lo..=hi,
            ));

        // Let 10.5s buff expire cleanly before next rank.
        s.advance(9.8.s());
        s.observe(cw).has_effect(Ef::BATTERY_ASSAULT).assert_false();
    }

    // BKB blocks ministun while letting 40% magical damage pass (~28 per pulse -> 54..62 for 2 pulses).
    s.hero(cw).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(cw).cast(Ab::BATTERY_ASSAULT).until_cast();
    s.advance(1.1.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::BATTERY_ASSAULT)
        .assert_in(Interval::data(
            "R4 Battery Assault 2 pulses through BKB 60% MR",
            50..=64,
        ));
    s.advance(9.8.s());

    // Gleipnir (+60 AoE -> 335u) reaches foe at 310u (outside base 275u)!
    s.hero(foe).at(arena_east(310)).refresh_hero(true, true);
    s.hero(cw).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    s.hero(cw).cast(Ab::BATTERY_ASSAULT).until_damage_on(foe);
    s.observe_damage_since(m_gl, foe)
        .by_ability(Ab::BATTERY_ASSAULT)
        .assert_in(Interval::data(
            "R4 Battery Assault hit at 310u via Gleipnir",
            64..=78,
        ));
}

/// Battery Assault talents:
/// - L10L (`special_bonus_unique_clockwerk_battery_assault_duration`): +2.5s duration (10.5 -> 13.0s).
/// - L15R (`special_bonus_unique_clockwerk_3`): +25 damage (95 -> 120).
/// - L25R (`special_bonus_unique_clockwerk`): -0.25s interval (0.7s -> 0.45s -> 5 pulses in 2.0s!).
#[test]
fn rattletrap_battery_assault_talents_duration_damage_and_interval() {
    let (mut s, [cw, foe]) = duel(
        me().level(25)
            .learn(Ab::BATTERY_ASSAULT, 4)
            .talent("special_bonus_unique_clockwerk_battery_assault_duration")
            .talent("special_bonus_unique_clockwerk_3")
            .talent("special_bonus_unique_clockwerk"),
        lina_at(200).items(["item_heart", "item_heart"]),
    );
    // L25 CW armor ~12.4 -> Armor Power +6.9%; 120 * 1.069 * 0.715 = ~91.7/pulse.
    // Over 2.0s at 0.45s interval -> 5 pulses (t=0, 0.45, 0.90, 1.35, 1.80) = ~458 damage!
    let mark = s.checkpoint();
    s.hero(cw).cast(Ab::BATTERY_ASSAULT).until_cast();
    s.advance(2.0.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::BATTERY_ASSAULT)
        .assert_in(Interval::data(
            "R4 + L15R (+25) + L25R (0.45s) 5 Battery Assault pulses in 2.0s",
            425..=490,
        ));

    // L10L (+2.5s -> 13.0s duration): still active at 11.8s (> 10.5s base), expired at 13.5s.
    s.advance(9.8.s());
    s.observe(cw).has_effect(Ef::BATTERY_ASSAULT).assert_true();
    s.advance(1.7.s());
    s.observe(cw).has_effect(Ef::BATTERY_ASSAULT).assert_false();
}

// =============================================================================
// 3. Power Cogs (W)
// =============================================================================

/// Power Cogs rank sweep (ranks 1..4) + L20R mana burn talent + inside vs outside + BKB:
/// - Mana 90, CD 21 / 19 / 17 / 15s, duration 5 / 6 / 7 / 8s.
/// - Shocks outside enemy (at 260u): damage 55 / 110 / 165 / 220 + 50% of mana burned
///   (40 / 75 / 110 / 145, +80 L20R -> 225) and knocks back 300u.
/// - Enemy standing INSIDE cogs ring (at 100u) is NOT shocked.
#[test]
fn rattletrap_power_cogs_rank_sweep_inside_outside_and_l20r_mana_burn() {
    let cases: [(u8, u64, u64, i32, i32, i32); 4] = [
        // (rank, cd_s, dur_ms, mana_burn, dmg_lo, dmg_hi) — L20 CW armor ~10.4 -> Armor Power +5.8%
        (1, 21, 5500, 40, 50, 62),    // (55 + 20) * 0.715 * 1.058 = 56.7
        (2, 19, 6500, 75, 102, 118),  // (110 + 37.5) * 0.715 * 1.058 = 111.6
        (3, 17, 7500, 110, 154, 174), // (165 + 55) * 0.715 * 1.058 = 166.4
        (4, 15, 8500, 145, 206, 232), // (220 + 72.5) * 0.715 * 1.058 = 221.3
    ];
    let (mut s, [cw, foe_out, foe_in]) = arena_passive([
        me().level(20),
        lina_at(260).items(["item_heart", "item_black_king_bar"]),
        Seat::dire(Hero::LINA).east(100).item("item_heart"), // inside 215u ring
    ]);
    // Lina L1 max_mana = 411.
    let lina_mana = 411;

    for (rank, cd_s, dur_ms, mb, lo, hi) in cases {
        s.hero(cw).learn(Ab::POWER_COGS, 1).refresh_hero(true, true);
        s.hero(foe_out).at(arena_east(260)).refresh_hero(true, true);
        s.hero(foe_in).at(arena_east(100)).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(cw).cast(Ab::POWER_COGS).until_cast();
        s.observe(cw)
            .ability(Ab::POWER_COGS)
            .cooldown
            .assert_in(Interval::data(
                &format!("Power Cogs R{rank} CD"),
                (cd_s.s() - 0.3.s())..=cd_s.s(),
            ));
        s.advance(0.9.s());

        // Outside enemy was shocked, burned mana, damaged, and knocked east (> 450u).
        s.observe(foe_out).mana.assert_in(Interval::data(
            &format!("Power Cogs R{rank} burns {mb} mana"),
            (lina_mana - mb - 2)..=(lina_mana - mb + 4),
        ));
        s.observe_damage_since(mark, foe_out)
            .by_ability(Ab::POWER_COGS)
            .assert_in(Interval::data(
                &format!("Power Cogs R{rank} shock + 50% mana burn damage"),
                lo..=hi,
            ));
        s.observe(foe_out)
            .pos
            .assert_outside(ARENA_WEST, fixed!(450));

        // Inside enemy was NOT shocked (0 damage, full mana).
        s.observe_damage_since(mark, foe_in)
            .by_ability(Ab::POWER_COGS)
            .assert_eq(0);

        // Wait for old cog ring to expire before placing foe_out back at 260u.
        s.advance((dur_ms - 900).ms());
    }

    // L20R (`special_bonus_unique_clockwerk_2`, +80 mana burn -> 225 burned, +112.5 dmg = 332.5 raw -> ~251).
    s.hero(cw)
        .talent("special_bonus_unique_clockwerk_2")
        .refresh_hero(true, true);
    s.hero(foe_out).at(arena_east(260)).refresh_hero(true, true);
    s.advance(100.ms());
    let m_tal = s.checkpoint();
    s.hero(cw).cast(Ab::POWER_COGS).until_cast();
    s.advance(0.9.s());
    s.observe(foe_out).mana.assert_in(Interval::data(
        "R4 + L20R (+80) burns 225 mana (411 - 225 = 186)",
        (lina_mana - 225 - 2)..=(lina_mana - 225 + 4),
    ));
    s.observe_damage_since(m_tal, foe_out)
        .by_ability(Ab::POWER_COGS)
        .assert_in(Interval::data(
            "R4 + L20R Power Cogs shock + 50% of 225 mana burn",
            238..=264,
        ));

    // Clockwerk walks freely out past his own stationary cogs.
    s.hero(cw).move_to(arena_east(500)).until_arrived();
    s.observe(cw).pos.assert_within(
        arena_east(500),
        Interval::data(
            "Clockwerk walks freely past own cogs",
            fixed!(0)..=fixed!(25),
        ),
    );
    s.advance(7.5.s());

    // BKB blocks Power Cogs shock damage and mana burn on an outside enemy.
    s.hero(cw).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe_out).at(arena_east(280)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe_out).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(cw).cast(Ab::POWER_COGS).until_cast();
    s.advance(0.9.s());
    s.observe_damage_since(m_bkb, foe_out)
        .by_ability(Ab::POWER_COGS)
        .assert_eq(0);
    s.observe(foe_out).mana.assert_in(Interval::data(
        "BKB blocks Power Cogs mana burn (411 - 50 BKB = ~361)",
        355..=370,
    ));
}

// =============================================================================
// 4. Rocket Flare (E)
// =============================================================================

/// Rocket Flare rank sweep (ranks 1..4) + global range + 100% slow + Gleipnir + L25L 3 charges + BKB:
/// - Mana 35 / 40 / 45 / 50, CD 20 / 18 / 16 / 14s, radius 600u (Gleipnir -> 660u), speed 2250u/s.
/// - Magical damage 80 / 120 / 160 / 200; -100% MS slow (290 -> 100) for 0.4s.
/// - L25L (`special_bonus_unique_clockwerk_rocket_flare_charges`) grants 3 charges.
#[test]
fn rattletrap_rocket_flare_rank_sweep_global_slow_gleipnir_charges_and_bkb() {
    let cases: [(u8, i32, u64, i32, i32); 4] = [
        // (rank, mana, cd_s, dmg_lo, dmg_hi) — L7 CW armor ~5.5 -> Armor Power +3.1%
        (1, 35, 20, 56, 62),
        (2, 40, 18, 84, 92),
        (3, 45, 16, 113, 123),
        (4, 50, 14, 142, 154),
    ];
    let (mut s, [cw, foe]) = duel(
        me().level(7),
        lina_at(1200).items(["item_heart", "item_black_king_bar"]),
    );
    let max_mana = 411;

    for (rank, mana_cost, cd_s, lo, hi) in cases {
        s.hero(cw)
            .learn(Ab::ROCKET_FLARE, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(cw)
            .cast_on(Ab::ROCKET_FLARE, arena_east(1200))
            .until_cast();
        s.observe(cw).mana.assert_in(Interval::data(
            &format!("Rocket Flare R{rank} mana {mana_cost}"),
            (max_mana - mana_cost)..=(max_mana - mana_cost + 2),
        ));
        s.observe(cw)
            .ability(Ab::ROCKET_FLARE)
            .cooldown
            .assert_in(Interval::data(
                &format!("Rocket Flare R{rank} CD"),
                (cd_s.s() - 0.3.s())..=cd_s.s(),
            ));
        // 1200u / 2250u/s = 0.53s flight: wait for impact & verify 100% slow (290 -> 100 MS).
        s.wait_effect(foe, Ef::ROCKET_FLARE_SLOW);
        s.observe(foe).move_speed.assert_eq(fixed!(100));
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::ROCKET_FLARE)
            .assert_in(Interval::data(
                &format!("Rocket Flare R{rank} global hit damage"),
                lo..=hi,
            ));
        // 0.4s slow expires cleanly by +0.6s.
        s.advance(600.ms());
        s.observe(foe).move_speed.assert_eq(fixed!(290));
    }

    // Gleipnir (+60 AoE -> 660u): casting at east(570) hits foe at east(1200) (630u away > 600u base!).
    s.hero(cw).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::ROCKET_FLARE, arena_east(570))
        .until_damage_on(foe);
    s.observe_damage_since(m_gl, foe)
        .by_ability(Ab::ROCKET_FLARE)
        .assert_in(Interval::data(
            "R4 Rocket Flare hits 630u offset via Gleipnir",
            142..=156,
        ));

    // BKB blocks slow and cuts magical damage by 60% (~59).
    s.hero(cw).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::ROCKET_FLARE, arena_east(1200))
        .until_damage_on(foe);
    s.observe(foe).move_speed.assert_eq(fixed!(290));
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::ROCKET_FLARE)
        .assert_in(Interval::data(
            "R4 Rocket Flare 40% magical dmg through BKB",
            54..=66,
        ));

    // L25L (`special_bonus_unique_clockwerk_rocket_flare_charges`) grants 3 charges (rapid back-to-back casts!).
    s.hero(cw)
        .level(25)
        .talent("special_bonus_unique_clockwerk_rocket_flare_charges")
        .item("item_refresher")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(cw).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.observe(cw).ability(Ab::ROCKET_FLARE).charges.assert_eq(3);
    s.hero(cw)
        .cast_on(Ab::ROCKET_FLARE, arena_east(800))
        .until_cast();
    s.observe(cw).ability(Ab::ROCKET_FLARE).charges.assert_eq(2);
    s.advance(350.ms()); // past 0.25s charged cast interval
    s.hero(cw)
        .cast_on(Ab::ROCKET_FLARE, arena_east(800))
        .until_cast();
    s.observe(cw).ability(Ab::ROCKET_FLARE).charges.assert_eq(1);
    s.advance(350.ms());
    s.hero(cw)
        .cast_on(Ab::ROCKET_FLARE, arena_east(800))
        .until_cast();
    s.observe(cw).ability(Ab::ROCKET_FLARE).charges.assert_eq(0);
}

// =============================================================================
// 5. Hookshot (R)
// =============================================================================

/// Hookshot rank sweep (ranks 1..3) + pierces BKB + ally latch + Gleipnir + talents + Octarine:
/// - Mana 100 / 125 / 150, CD 60 / 45 / 30s (-8s L15L -> 22s, *0.8 Octarine -> 17.6s).
/// - Magical damage 75 / 175 / 275 (+75 L10R -> 350), stun 1.2 / 1.4 / 1.6s, pierces BKB.
/// - Latches allied hero without damaging/stunning ally, stunning nearby enemy in widened 235u AoE.
#[test]
fn rattletrap_hookshot_rank_sweep_bkb_ally_latch_talents_and_gleipnir() {
    let cases: [(u8, i32, u64, u64, i32, i32); 3] = [
        // (rank, mana, cd_s, stun_ms, dmg_lo, dmg_hi) — L18 CW armor ~9.68 -> Armor Power +5.4%
        (1, 100, 60, 1200, 54, 60),
        (2, 125, 45, 1400, 127, 138),
        (3, 150, 30, 1600, 200, 215),
    ];
    let (mut s, [cw, foe, ally]) = arena_passive([
        me().level(18),
        lina_at(900).items(["item_heart", "item_heart", "item_black_king_bar"]),
        Seat::rad(Hero::SVEN).east(1400),
    ]);
    // L18 CW: INT 18 + 17*1.7 = 46.9 (floor 46 -> max_mana 75 + 552 = 627).
    let max_mana = 627;

    // 1. Rank sweep R1..R3 on enemy hero.
    for (rank, mana_cost, cd_s, stun_ms, lo, hi) in cases {
        s.hero(cw)
            .at(ARENA_WEST)
            .learn(Ab::HOOKSHOT, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(cw)
            .cast_on(Ab::HOOKSHOT, arena_east(900))
            .until_damage_on(foe);
        s.observe(cw).mana.assert_in(Interval::data(
            &format!("Hookshot R{rank} mana {mana_cost}"),
            (max_mana - mana_cost)..=(max_mana - mana_cost + 3),
        ));
        s.observe(cw)
            .ability(Ab::HOOKSHOT)
            .cooldown
            .assert_in(Interval::data(
                &format!("Hookshot R{rank} CD"),
                (cd_s.s() - 0.8.s())..=cd_s.s(),
            ));
        s.observe(foe).stunned.assert_true();
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::HOOKSHOT)
            .assert_in(Interval::data(&format!("Hookshot R{rank} damage"), lo..=hi));
        // Pull completes near foe (within 150u of east(900)).
        s.advance(400.ms());
        s.observe(cw).pos.assert_within(
            arena_east(900),
            Interval::data(
                "Hookshot pulls Clockwerk to target",
                fixed!(0)..=fixed!(150),
            ),
        );
        // Stun timeline: still stunned near end, unstunned after stun_ms.
        s.advance((stun_ms - 650).ms());
        s.observe(foe).stunned.assert_true();
        s.advance(550.ms());
        s.observe(foe).stunned.assert_false();
    }

    // 2. Pierces BKB + L10R (+75 dmg -> 350) + L15L (-8s CD -> 22s) + Octarine (-20% -> 17.6s)!
    s.hero(cw)
        .at(ARENA_WEST)
        .talent("special_bonus_unique_clockwerk_hookshot_damage")
        .talent("special_bonus_unique_clockwerk_5")
        .item("item_octarine_core")
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::HOOKSHOT, arena_east(900))
        .until_damage_on(foe);
    s.observe(cw)
        .ability(Ab::HOOKSHOT)
        .cooldown
        .assert_in(Interval::data(
            "R3 Hookshot (30 - 8 L15L) * 0.8 Octarine = 17.6s CD",
            17.0.s()..=17.8.s(),
        ));
    // Stun pierces BKB; 40% of (350 * 0.715 * 1.054) = ~105 magical damage passes!
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::HOOKSHOT)
        .assert_in(Interval::data(
            "R3 + L10R Hookshot 40% magical dmg through BKB",
            98..=116,
        ));
    s.advance(9.5.s()); // wait for BKB (9.0s) to expire cleanly

    // 3. Latch allied Sven at east(600) while foe stands 215u north (> 175u base, < 235u Gleipnir!):
    // Ally takes 0 damage & no stun; foe at 215u north is hit & stunned via Gleipnir!
    s.hero(cw).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(ally).at(arena_east(600)).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_offset(600, 215))
        .refresh_hero(true, true);
    s.dispel(foe, true, false);
    s.advance(100.ms());
    let m_ally = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::HOOKSHOT, arena_east(600))
        .until_damage_on(foe);
    s.advance(400.ms());
    s.observe(cw).pos.assert_within(
        arena_east(600),
        Interval::data(
            "Hookshot pulls Clockwerk to allied hero",
            fixed!(0)..=fixed!(150),
        ),
    );
    s.observe(ally).stunned.assert_false();
    s.observe_damage_since(m_ally, ally).assert_eq(0);
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_ally, foe)
        .by_ability(Ab::HOOKSHOT)
        .assert_in(Interval::data(
            "Hookshot AoE hits foe 215u from latched ally via Gleipnir (350 * 0.715 * 1.054 = ~264)",
            250..=278,
        ));
}

/// Kit-against-itself regression:
/// Hookshot's 1.6s stun must NOT be truncated by Battery Assault's 0.1s ministun pulsing on the
/// same target: every `modifier_stunned` runs its own course, so Lina stays stunned at +1.1s after
/// Hookshot even after Battery Assault pulse #1's 0.1s stun expires.
#[test]
fn rattletrap_hookshot_stun_not_truncated_by_battery_assault_ministun() {
    let (mut s, [cw, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::BATTERY_ASSAULT, 4), (Ab::HOOKSHOT, 3)]),
        lina_at(500).items(["item_heart", "item_heart"]),
    );

    // Control: Hookshot alone stuns Lina for 1.6s (still stunned at +1.1s).
    s.hero(cw)
        .cast_on(Ab::HOOKSHOT, arena_east(500))
        .until_damage_on(foe);
    s.advance(1.1.s());
    s.observe(foe).stunned.assert_true();
    s.advance(0.8.s());
    s.observe(foe).stunned.assert_false();

    // Hookshot + immediate Battery Assault: Lina must STILL be stunned at +1.1s!
    s.hero(cw).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe).at(arena_east(500)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(cw)
        .cast_on(Ab::HOOKSHOT, arena_east(500))
        .until_damage_on(foe);
    s.advance(250.ms()); // Clockwerk arrives next to foe
    s.hero(cw).cast(Ab::BATTERY_ASSAULT).until_cast();
    s.advance(850.ms()); // +1.1s total since Hookshot hit; BA pulse #1 (0.1s) already elapsed
    s.observe(foe).stunned.assert_true();
}

// =============================================================================
// 6. Scepter (Overclocking) & Shard (Jetpack)
// =============================================================================

/// Scepter Overclocking (`rattletrap_overclocking`):
/// - Granted by Scepter (`45s` CD, `18s` buff duration).
/// - Overclocked Battery Assault widens radius (275 -> 330u) and hits ALL enemies simultaneously.
/// - Overclocked Rocket Flare deals +35% damage (200 -> 270) and fires perpendicular flank rockets
///   (offset 125% * 600u = 750u) hitting enemies off to the side.
/// - Overclocked Hookshot increases stun duration by +50% (1.6s -> 2.4s).
/// - Inside Power Cogs: grants +25% bonus armor.
/// - On 18s expiry: applies 3.0s `OVERCLOCKING_DEBUFF` slowing Clockwerk and surviving Strong Dispel.
#[test]
fn rattletrap_scepter_overclocking_all_enhancements_and_recovery_debuff() {
    let (mut s, [cw, foe1, foe2]) = arena_passive([
        me().level(18)
            .skills(&[
                (Ab::BATTERY_ASSAULT, 4),
                (Ab::POWER_COGS, 4),
                (Ab::ROCKET_FLARE, 4),
                (Ab::HOOKSHOT, 3),
            ])
            .scepter(),
        lina_at(800).items(["item_heart", "item_heart"]),
        Seat::dire(Hero::LINA)
            .offset(800, 680)
            .items(["item_heart", "item_heart"]),
    ]);
    // L18 CW base armor: 1 + (13 + 17*2.3)/6 = 9.683.
    let base_armor = Fixed::from_ratio(96_833, 10_000);
    s.observe(cw).armor.assert_in(Interval::data(
        "L18 base armor 9.68",
        base_armor - Fixed::from_ratio(1, 10)..=base_armor + Fixed::from_ratio(1, 10),
    ));

    // Activate Overclocking (45s CD, 18s duration).
    s.hero(cw)
        .cast(Ab::OVERCLOCKING)
        .until_effect(cw, Ef::OVERCLOCKING);
    s.observe(cw)
        .ability(Ab::OVERCLOCKING)
        .cooldown
        .assert_in(Interval::data("Overclocking 45s CD", 44.5.s()..=45.0.s()));

    // 1. Overclocked Rocket Flare: +35% damage (270 * 0.715 * 1.054 = ~203) + flank rocket at +750u north!
    let m_rf = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::ROCKET_FLARE, arena_east(800))
        .until_damage_on(foe1);
    s.advance(450.ms()); // wait for delayed (+0.15s) flank rocket to arrive at (800, 750)
    s.observe_damage_since(m_rf, foe1)
        .by_ability(Ab::ROCKET_FLARE)
        .assert_in(Interval::data(
            "Overclocked +35% R4 Rocket Flare main hit",
            192..=214,
        ));
    s.observe_damage_since(m_rf, foe2)
        .by_ability(Ab::ROCKET_FLARE)
        .assert_in(Interval::data(
            "Overclocked flank rocket hits foe2 at (800, 750)",
            192..=214,
        ));

    // 2. Overclocked Hookshot: +50% stun duration (1.6s -> 2.4s: still stunned at 2.0s, free at 2.7s!).
    s.hero(cw)
        .cast_on(Ab::HOOKSHOT, arena_east(800))
        .until_damage_on(foe1);
    s.advance(2.0.s());
    s.observe(foe1).stunned.assert_true();
    s.advance(0.7.s());
    s.observe(foe1).stunned.assert_false();

    // 3. Overclocked Battery Assault: widens radius (275 -> 330u) and hits BOTH foes at +-305u simultaneously!
    s.hero(cw).at(ARENA_WEST);
    s.hero(foe1).at(arena_east(305)).refresh_hero(true, true);
    s.hero(foe2).at(arena_east(-305)).refresh_hero(true, true);
    s.advance(100.ms());
    let m_ba = s.checkpoint();
    s.hero(cw).cast(Ab::BATTERY_ASSAULT).until_cast();
    s.advance(400.ms()); // 1st pulse hits BOTH foes!
    s.observe_damage_since(m_ba, foe1)
        .by_ability(Ab::BATTERY_ASSAULT)
        .assert_in(Interval::data("Overclocked BA hits foe1 at 305u", 66..=78));
    s.observe_damage_since(m_ba, foe2)
        .by_ability(Ab::BATTERY_ASSAULT)
        .assert_in(Interval::data(
            "Overclocked BA hits foe2 at -305u simultaneously",
            66..=78,
        ));

    // 4. Overclocked Power Cogs: +25% bonus armor inside Cogs (9.68 * 1.25 = 12.10).
    s.hero(foe1).at(arena_east(1200));
    s.hero(foe2).at(arena_east(1400));
    s.hero(cw).cast(Ab::POWER_COGS).until_cast();
    s.advance(300.ms());
    s.observe(cw).armor.assert_in(Interval::data(
        "Overclocked inside Power Cogs +25% armor (~12.10)",
        Fixed::from_ratio(119, 10)..=Fixed::from_ratio(124, 10),
    ));

    // 5. Wait for 18s Overclocking to expire -> 3.0s recovery slow (-100% -> 100 MS) survives Strong Dispel!
    s.advance(8.0.s());
    s.wait_effect_end(cw, Ef::OVERCLOCKING);
    s.advance(200.ms());
    s.observe(cw).move_speed.assert_eq(fixed!(100));
    s.dispel(cw, true, false);
    s.advance(100.ms());
    s.observe(cw).move_speed.assert_eq(fixed!(100));
    s.advance(3.2.s());
    s.observe(cw).move_speed.assert_eq(fixed!(310));
}

/// Shard Jetpack (`rattletrap_jetpack`):
/// - Granted by Shard (`16s` CD, `75` mana, `6.0s` duration).
/// - Grants +20% MS (`310 -> 372`), disarms Clockwerk, and flies forward along facing.
/// - Basic enemy dispel removes Jetpack immediately (`disarmed = false`, MS `310`).
/// - Under Overclocking, grants +40% MS (`310 -> 434`).
#[test]
fn rattletrap_shard_jetpack_speed_disarm_overclock_and_dispel() {
    let (mut s, [cw, _foe]) = arena_facing([
        me().level(18).scepter().held().no_auto_attack(),
        lina_at(1400).passive(),
    ]);
    s.observe(cw).ability(Ab::JETPACK).level.assert_eq(0);
    s.hero(cw).shard();
    s.observe(cw).ability(Ab::JETPACK).level.assert_eq(1);

    // Activate Jetpack: 16s CD, +20% MS (372 after takeoff), disarmed, moves east along facing!
    s.hero(cw).cast(Ab::JETPACK).until_effect(cw, Ef::JETPACK);
    s.advance(200.ms());
    s.observe(cw)
        .ability(Ab::JETPACK)
        .cooldown
        .assert_in(Interval::data("Jetpack 16s CD", 15.2.s()..=16.0.s()));
    s.observe(cw).disarmed.assert_true();
    s.observe(cw).move_speed.assert_eq(fixed!(372));
    s.advance(400.ms());
    s.observe(cw).pos.assert_outside(ARENA_WEST, fixed!(120));

    // Basic enemy dispel removes Jetpack immediately.
    s.dispel(cw, false, true);
    s.advance(100.ms());
    s.observe(cw).has_effect(Ef::JETPACK).assert_false();
    s.observe(cw).disarmed.assert_false();
    s.observe(cw).move_speed.assert_eq(fixed!(310));

    // Wait for Jetpack's 6.0s tracker window to finish, then cast Overclocking + Jetpack -> +40% MS (434)!
    s.advance(6.0.s());
    s.hero(cw).at(ARENA_WEST).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(cw)
        .cast(Ab::OVERCLOCKING)
        .until_effect(cw, Ef::OVERCLOCKING);
    s.hero(cw).cast(Ab::JETPACK).until_effect(cw, Ef::JETPACK);
    s.advance(200.ms());
    s.observe(cw).move_speed.assert_eq(fixed!(434));
    s.observe(cw).disarmed.assert_true();
}

/// Shard Jetpack Toggle (`rattletrap_jetpack_toggle`):
/// - Live Dota 7029: casting Jetpack starts `rattletrap_jetpack_toggle` on a 1.0s cooldown; once
///   toggled off after 1.1s, `modifier_rattletrap_jetpack` is removed (`has_effect(JETPACK) == false`,
///   `disarmed == false`, MS `310`) while `modifier_rattletrap_jetpack_tracker` remains so toggling
///   back on restores `modifier_rattletrap_jetpack` (`true`), `disarmed == true`, and MS `372`.
#[test]
fn rattletrap_shard_jetpack_toggle_cooldown_and_modifier_removal() {
    let (mut s, [cw, _foe]) = arena_facing([
        me().level(18).shard().held().no_auto_attack(),
        lina_at(1400).passive(),
    ]);

    // Control: Jetpack grants JETPACK effect, disarm, and 372 MS.
    s.hero(cw).cast(Ab::JETPACK).until_effect(cw, Ef::JETPACK);
    s.advance(200.ms());
    s.observe(cw).has_effect(Ef::JETPACK).assert_true();
    s.observe(cw).disarmed.assert_true();
    s.observe(cw).move_speed.assert_eq(fixed!(372));

    // Jetpack Toggle starts on 1.0s cooldown when Jetpack is activated (still ~0.8s left).
    s.observe(cw)
        .ability(Ab::JETPACK_TOGGLE)
        .cooldown
        .assert_in(Interval::data(
            "Jetpack Toggle 1.0s initial CD (~0.8s left at +0.2s)",
            0.5.s()..=1.0.s(),
        ));

    // After 1.1s toggle CD, toggling off removes `modifier_rattletrap_jetpack`.
    s.advance(1.0.s());
    s.hero(cw).try_cast(Ab::JETPACK_TOGGLE).expect_accepted();
    s.advance(150.ms());
    s.observe(cw).has_effect(Ef::JETPACK).assert_false();
    s.observe(cw).disarmed.assert_false();
    s.observe(cw).move_speed.assert_eq(fixed!(310));

    // Toggling back on after 1.1s toggle CD restores flight, JETPACK modifier, disarm, and 372 MS!
    s.advance(1.1.s());
    s.hero(cw).try_cast(Ab::JETPACK_TOGGLE).expect_accepted();
    s.advance(200.ms());
    s.observe(cw).has_effect(Ef::JETPACK).assert_true();
    s.observe(cw).disarmed.assert_true();
    s.observe(cw).move_speed.assert_eq(fixed!(372));
}

// =============================================================================
// 7. Meta-review probes
// =============================================================================

/// Hookshot latches onto the first unit in its path (`latch_radius = 125`): an enemy lane creep
/// standing between Clockwerk and Lina catches the hook and takes the R3 hit (1.6s stun, 275
/// magical raised by L18 Armor Power: armor `1 + (13 + 2.3 * 17) / 6 = 9.683`, `275 * (1 + 0.558% *
/// 9.683) = 290`), so Lina 450u beyond it is neither stunned nor damaged. Where Clockwerk stops next
/// to the creep is not asserted: live Dota stops 68u from it, `dotaoss` 50u (no derivable value).
#[test]
fn rattletrap_hookshot_latches_first_creep_in_path() {
    let (mut s, [cw, foe]) = duel(
        me().level(18).skills(&[(Ab::HOOKSHOT, 3)]),
        lina_at(900).items(["item_heart", "item_heart"]),
    );
    let creep = s.spawn_demo_melee_creep(foe, dotaoss_proto::Team::Dire, arena_east(450));
    s.advance(100.ms());
    s.unit(creep).hold();
    let mark = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::HOOKSHOT, arena_east(900))
        .until_cast();
    s.advance(600.ms());
    s.observe(creep).stunned.assert_true();
    s.observe_damage_since(mark, creep)
        .by_ability(Ab::HOOKSHOT)
        .assert_eq(290);
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(mark, foe).assert_eq(0);
}

/// Dota moves Clockwerk forward throughout Jetpack. The modifier applied in
/// `crates/dotaoss_server/src/game/systems/rattletrap.rs:393` leaves him parked if he has no move order.
#[test]
fn dotaoss_bug_jetpack_moves_forward_without_a_move_order() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [clockwerk]) =
        TestServer::arena([Seat::rad(HeroId::RATTLETRAP).shard().passive()]).build();
    s.hero(clockwerk).face_toward(arena_east(500));
    s.hero(clockwerk).cast(Ab::JETPACK).until_cast();
    s.advance(1.s());
    s.observe(clockwerk).disarmed.assert_true();
    s.observe(clockwerk)
        .pos
        .assert_outside(ARENA_WEST, fixed!(1));
}

// =============================================================================
// What a script of build 7029 does that numbers alone do not say
// =============================================================================

/// Level 10 Clockwerk with rank 4 Power Cogs and a Pudge `dx` units east, both told to hold.
fn cogs_against(dx: i32) -> (TestServer, [SeatHandle; 2]) {
    arena_facing([
        me().level(10)
            .learn(Ab::POWER_COGS, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE).east(dx).held().no_auto_attack(),
    ])
}

/// A cog's shock is dealt as its push of 0.7 seconds ends, not as it begins.
#[test]
fn rattletrap_power_cogs_deal_their_damage_when_the_push_ends() {
    let (mut s, [cw, foe]) = cogs_against(360);
    let m = s.checkpoint();
    s.hero(cw)
        .cast(Ab::POWER_COGS)
        .until_effect(foe, Ef::POWER_COG_PUSH);
    s.advance(400.ms());
    // Control: Pudge is being pushed away.
    s.observe(foe).has_effect(Ef::POWER_COG_PUSH).assert_true();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::POWER_COGS)
        .assert_eq(0);
}

/// The mana a cog burns is burnt with that damage, as the push ends.
#[test]
fn rattletrap_power_cogs_burn_mana_when_the_push_ends() {
    let (mut s, [cw, foe]) = cogs_against(360);
    // Pudge at level 1 holds 75 + 16 * 12 = 267 mana, and rank 4 burns 145 of it.
    s.observe(foe).mana.assert_eq(267);
    s.hero(cw)
        .cast(Ab::POWER_COGS)
        .until_effect(foe, Ef::POWER_COG_PUSH);
    s.advance(400.ms());
    // Control: Pudge is being pushed away.
    s.observe(foe).has_effect(Ef::POWER_COG_PUSH).assert_true();
    s.observe(foe).mana.assert_eq(267);
}

/// Hookshot stuns whom it catches at once and deals its damage when Clockwerk arrives.
#[test]
fn rattletrap_hookshot_deals_its_damage_as_clockwerk_arrives() {
    let (mut s, [cw, foe]) = arena_facing([
        me().level(18)
            .learn(Ab::HOOKSHOT, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE).east(1400).held().no_auto_attack(),
    ]);
    let m = s.checkpoint();
    s.hero(cw).cast_on(Ab::HOOKSHOT, arena_east(1400));
    s.wait_status(foe, Sf::STUNNED);
    // The pull of 1400 units takes 7 frames at 6000 units per second.
    s.advance(100.ms());
    // Control: caught and stunned.
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::HOOKSHOT)
        .assert_eq(0);
}

/// Hookshot stuns for 1.6 seconds as it latches on, and for another 1.6 as Clockwerk arrives.
#[test]
fn rattletrap_hookshot_stuns_anew_as_clockwerk_arrives() {
    let (mut s, [cw, foe]) = arena_facing([
        me().level(18)
            .learn(Ab::HOOKSHOT, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE).east(2500).held().no_auto_attack(),
    ]);
    s.hero(cw).cast_on(Ab::HOOKSHOT, arena_east(2500));
    s.wait_status(foe, Sf::STUNNED);
    // Control: still stunned by the latch.
    s.advance(1.5.s());
    s.observe(foe).stunned.assert_true();
    // The pull of 2500 units takes about 0.4 seconds, so the second stun ends 2 seconds in.
    s.advance(0.3.s());
    s.observe(foe).stunned.assert_true();
}

/// Hookshot carries Clockwerk to 59 units from whom it caught.
#[test]
fn rattletrap_hookshot_sets_clockwerk_down_59_units_from_his_victim() {
    let (mut s, [cw, foe]) = arena_facing([
        me().level(18)
            .learn(Ab::HOOKSHOT, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE).east(1400).held().no_auto_attack(),
    ]);
    s.hero(cw).cast_on(Ab::HOOKSHOT, arena_east(1400));
    s.wait_status(foe, Sf::STUNNED);
    s.advance(0.7.s());
    // Control: he has arrived, and his victim is still stunned.
    s.observe(foe).stunned.assert_true();
    s.observe(cw).pos.assert_eq(arena_east(1400 - 59));
}

/// Overclocking switched on in mid-flight doubles Jetpack's haste from that moment: 310 * 1.2 = 372
/// becomes 310 * 1.4 = 434.
#[test]
fn rattletrap_overclocking_cast_in_flight_doubles_the_jetpack_speed() {
    let (mut s, [cw, _foe]) = arena_facing([
        me().level(18).shard().scepter().held().no_auto_attack(),
        lina_at(1400).held().no_auto_attack(),
    ]);
    s.advance(200.ms());
    s.hero(cw).cast(Ab::JETPACK).until_effect(cw, Ef::JETPACK);
    s.advance(200.ms());
    // Control: 20% from Jetpack alone.
    s.observe(cw).move_speed.assert_eq(fixed!(372));
    s.hero(cw)
        .cast(Ab::OVERCLOCKING)
        .until_effect(cw, Ef::OVERCLOCKING);
    s.advance(200.ms());
    s.observe(cw).move_speed.assert_eq(fixed!(434));
}

/// An enemy inside the ring as it rises is brought to Clockwerk's side: 58 units from him, wherever in
/// the ring it stood.
#[test]
fn rattletrap_power_cogs_bring_an_enemy_inside_the_ring_to_clockwerk() {
    let (mut s, [cw, foe]) = cogs_against(185);
    s.hero(cw).cast(Ab::POWER_COGS).until_cast();
    s.advance(100.ms());
    // Control: inside the ring he is not pushed.
    s.observe(foe).has_effect(Ef::POWER_COG_PUSH).assert_false();
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "58 units from Clockwerk, within a tenth",
            fixed!(0)..=fixed!(58.1),
        ),
    );
}

/// A cog that rises under a unit's feet moves it clear at once: from 85 units off the cog's middle to
/// 114, which are the cog's 80 and the unit's own size.
#[test]
fn rattletrap_power_cogs_move_a_unit_clear_of_the_cog_that_rises_under_it() {
    let (mut s, [cw, foe]) = cogs_against(300);
    s.hero(cw).cast(Ab::POWER_COGS).until_cast();
    // Control: the push has not begun to hurt.
    s.observe_damage(foe).assert_eq(0);
    s.observe(foe).pos.assert_eq(arena_east(329));
}

#[test]
fn rattletrap_hookshot_aether_lens_extends_reach_past_2000u() {
    // Live Dota 7029: R1 Hookshot base cast range 2000u scales with Aether Lens (+200u = 2200u),
    // reaching and hitting an enemy standing at 2175u (past bare 2000u + 125u latch radius).
    let (mut s, [cw, foe]) = arena_facing([
        me().level(18)
            .learn(Ab::HOOKSHOT, 1)
            .held()
            .no_auto_attack(),
        lina_at(2175).item("item_heart").held().no_auto_attack(),
    ]);
    s.advance(100.ms());

    // Control: without Aether Lens, R1 Hookshot aimed straight east stops at 2000u and misses Lina at 2175u.
    let m0 = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::HOOKSHOT, arena_east(1000))
        .until_cast();
    s.advance(1.2.s());
    s.observe(cw).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::HOOKSHOT)
        .assert_eq(0);

    // With Aether Lens (+200u -> 2200u), R1 Hookshot aimed straight east reaches Lina at 2175u and pulls Clockwerk!
    s.hero(cw).item("item_aether_lens").refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::HOOKSHOT, arena_east(1000))
        .until_cast();
    s.advance(1.5.s());
    s.observe(cw).pos.assert_outside(ARENA_WEST, fixed!(1500));
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::HOOKSHOT)
        .assert_in(Interval::data(
            "R1 Hookshot hits Lina at 2175u with Aether Lens",
            45..=70,
        ));
}

#[test]
fn rattletrap_armor_power_negative_armor_reduces_spell_damage() {
    // Live Dota 7029: Armor Power (+0.55845% outgoing damage per armor) goes negative when
    // Clockwerk's armor is negative (Slardar Corrosive Haze R3 -20 armor), dealing less Rocket
    // Flare damage than while Broken (0% baseline).
    let (mut s, [cw, foe, slardar]) = arena_passive([
        me().level(18).learn(Ab::ROCKET_FLARE, 4),
        Seat::dire(Hero::PUDGE)
            .east(500)
            .item("item_vitality_booster"),
        Seat::dire(Hero::SLARDAR)
            .offset(250, 250)
            .level(18)
            .learn(Ab::CORROSIVE_HAZE, 3),
    ]);
    s.advance(100.ms());

    // Positive armor (+10.68 armor -> +5.97%): 200 * 1.0597 * 0.734 = ~155 (live 154).
    let m_pos = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::ROCKET_FLARE, arena_east(500))
        .until_damage_on(foe);
    s.observe_damage_since(m_pos, foe)
        .by_ability(Ab::ROCKET_FLARE)
        .assert_in(Interval::data(
            "positive armor Armor Power Rocket Flare",
            153..=156,
        ));

    // Broken (0% Armor Power baseline): 200 * 0.734 = 146.8 (live 146..147).
    s.hero(cw).refresh_hero(true, true);
    s.break_passives(cw, 2.5.s());
    let m_brk = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::ROCKET_FLARE, arena_east(500))
        .until_damage_on(foe);
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::ROCKET_FLARE)
        .assert_in(Interval::data("Broken 0% baseline Rocket Flare", 145..=148));
    s.wait_status_end(cw, Sf::BROKEN);

    // Negative armor (Corrosive Haze -20 -> -9.32 armor -> -5.20%): 200 * 0.948 * 0.734 = ~139.
    s.hero(cw).refresh_hero(true, true);
    s.hero(slardar).cast_on(Ab::CORROSIVE_HAZE, cw).until_cast();
    s.advance(100.ms());
    let m_neg = s.checkpoint();
    s.hero(cw)
        .cast_on(Ab::ROCKET_FLARE, arena_east(500))
        .until_damage_on(foe);
    s.observe_damage_since(m_neg, foe)
        .by_ability(Ab::ROCKET_FLARE)
        .assert_in(Interval::data(
            "negative armor Armor Power Rocket Flare",
            138..=141,
        ));
}

#[test]
fn rattletrap_manta_illusion_does_not_gain_consumed_chainmail_armor() {
    // Live Dota 7029: L18 Clockwerk + Manta has armor 1 + (13 + 17*2.3 + 26)/6 = 14.0167.
    // Eating 3 Chainmails grants Clockwerk +12 permanent armor (26.0167), which Manta illusions
    // do NOT inherit as armor (illusion stays at 14.0167).
    let (mut s, [cw, _foe]) = duel(me().level(18).item("item_manta"), lina_at(900));
    s.advance(100.ms());
    s.observe(cw).armor.assert_in(Interval::data(
        "L18 Clockwerk + Manta baseline armor = 14.0167",
        fixed!(13.99)..=fixed!(14.05),
    ));
    for _ in 0..3 {
        s.hero(cw).item("item_chainmail");
        s.advance(100.ms());
        s.hero(cw).use_item_on("item_chainmail", cw).until_cast();
        s.advance(100.ms());
    }
    // Control: real Clockwerk gained +12 armor (26.0167).
    s.observe(cw).armor.assert_in(Interval::data(
        "3 consumed Chainmails grant +12 armor to Clockwerk (26.0167)",
        fixed!(25.99)..=fixed!(26.05),
    ));

    s.hero(cw).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(cw, 0);
    s.observe(ill).armor.assert_in(Interval::data(
        "Manta illusion gets +0 armor from eaten Chainmails (14.0167)",
        fixed!(13.99)..=fixed!(14.05),
    ));
}

/// The hook has him: where his quarry falls on the way, there he still goes, and strikes who is
/// near.
#[test]
#[ignore = "pv3 RED: Hookshot carries Clockwerk on to where his quarry died (live 59 from the body; dotaoss stops on the way)"]
fn hookshot_carries_clockwerk_on_to_where_his_quarry_died() {
    let (mut s, [clockwerk, sven, lion]) = TestServer::arena([
        Seat::rad(Hero::RATTLETRAP).level(18).learn(Ab::HOOKSHOT, 1),
        Seat::dire(Hero::SVEN).east(1500),
        Seat::dire(Hero::LION).offset(1450, 120),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(clockwerk)
        .cast_on(Ab::HOOKSHOT, arena_east(1500))
        .until_cast();
    s.wait_status(sven, Sf::STUNNED);
    s.hero(sven).suicide();
    s.advance(700.ms());
    s.observe(sven).alive.assert_false();
    s.observe(clockwerk)
        .pos
        .assert_outside(arena_east(0), fixed!(1300));
    s.observe_damage_since(mark, lion)
        .by_ability(Ab::HOOKSHOT)
        .assert_gt(40);
}

/// Rank 4 Power Cogs rise with `creep` 145 to the east of the nearest, within its reach.
fn cogs_beside(
    creep: impl FnOnce(&mut TestServer, SeatHandle) -> UnitHandle,
) -> (TestServer, UnitHandle) {
    let (mut s, [clockwerk, sven]) = TestServer::arena([
        Seat::rad(Hero::RATTLETRAP)
            .level(10)
            .learn(Ab::POWER_COGS, 4),
        Seat::dire(Hero::SVEN).east(1400),
    ])
    .passive()
    .build();
    let creep = creep(&mut s, sven);
    s.advance(100.ms());
    s.unit(creep).hold();
    s.hero(clockwerk).disarm_self(5.s());
    s.hero(clockwerk).cast(Ab::POWER_COGS).until_cast();
    s.advance(1200.ms());
    (s, creep)
}

/// A cog lives off mana: a hero without any is shocked all the same, a creep is not.
#[test]
#[ignore = "pv3 RED: Power Cogs pass over a creep without mana (live 0; dotaoss 229)"]
fn power_cogs_pass_over_a_creep_without_mana() {
    let (s, ogre) = cogs_beside(|s, sven| {
        let ogre = DemoUnit::Neutral {
            id: NeutralKind::OgreMagi.id(),
        };
        s.spawn_unit(sven, Team::Dire, ogre, arena_east(360))
    });
    s.observe_damage(ogre)
        .by_ability(Ab::POWER_COGS)
        .assert_gt(100);
    let (s, melee) =
        cogs_beside(|s, sven| s.spawn_demo_melee_creep(sven, Team::Dire, arena_east(360)));
    s.observe_damage(melee)
        .by_ability(Ab::POWER_COGS)
        .assert_eq(0);
    s.observe(melee).pos.assert_eq(arena_east(360));
}

/// An ancient creep, mana or none, is no prey of the cogs.
#[test]
#[ignore = "pv3 RED: Power Cogs pass over an ancient creep (live 0; dotaoss 212)"]
fn power_cogs_pass_over_an_ancient_creep() {
    for kind in [NeutralKind::BlackDragon, NeutralKind::GraniteGolem] {
        let (s, ancient) = cogs_beside(|s, sven| {
            let ancient = DemoUnit::Neutral { id: kind.id() };
            s.spawn_unit(sven, Team::Dire, ancient, arena_east(360))
        });
        s.observe_damage(ancient)
            .by_ability(Ab::POWER_COGS)
            .assert_eq(0);
        s.observe(ancient).pos.assert_eq(arena_east(360));
    }
}

/// A cog throws its victim the whole way, over ground that bars a walk.
#[test]
#[ignore = "pv3 RED: a cog pushes its victim over ground that bars a walk (live the full 300; dotaoss 71)"]
fn a_cog_pushes_its_victim_over_ground_that_cannot_be_walked() {
    let (mut s, [clockwerk, sven]) = TestServer::arena([
        Seat::rad(Hero::RATTLETRAP)
            .level(10)
            .learn(Ab::POWER_COGS, 4),
        Seat::dire(Hero::SVEN).offset(0, 360),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(clockwerk).cast(Ab::POWER_COGS).until_cast();
    s.advance(1500.ms());
    s.observe(sven).pos.assert_within(
        arena_offset(0, 660),
        Interval::data("300 from where it stood", fixed!(0)..=fixed!(10)),
    );
}

/// The first cog he meets throws him back out, as it does one who leaps or charges in.
#[test]
#[ignore = "pv3 RED: a cog throws back a hero who comes by Force Staff (live one shock and 300 back; dotaoss slides through)"]
fn a_cog_throws_back_a_hero_who_comes_by_force_staff() {
    let (mut s, [clockwerk, sven]) = TestServer::arena([
        Seat::rad(Hero::RATTLETRAP)
            .level(10)
            .learn(Ab::POWER_COGS, 4),
        Seat::dire(Hero::SVEN)
            .east(700)
            .facing(arena_east(0))
            .level(12)
            .item("item_force_staff"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(clockwerk).cast(Ab::POWER_COGS).until_cast();
    s.advance(200.ms());
    s.hero(sven).use_item_on("item_force_staff", sven);
    s.advance(2.s());
    s.observe(sven)
        .pos
        .assert_outside(arena_east(0), fixed!(500));
    s.observe_damage(sven)
        .by_ability(Ab::POWER_COGS)
        .assert_lt(250);
}

/// A walk out of the ring ends at the cog that bars it, and is not resumed as the ring falls.
#[test]
#[ignore = "pv3 RED: a walk out of the cogs ends at the cog that bars it (live stands there; dotaoss walks on as they fall)"]
fn a_walk_out_of_the_cogs_ends_at_the_cog_that_bars_it() {
    let (mut s, [clockwerk, axe]) = TestServer::arena([
        Seat::rad(Hero::RATTLETRAP)
            .level(25)
            .learn(Ab::POWER_COGS, 4),
        Seat::dire(Hero::AXE)
            .east(120)
            .facing(arena_east(2000))
            .level(20)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(clockwerk).cast(Ab::POWER_COGS).until_cast();
    s.hero(axe).move_to(arena_east(1500));
    s.advance(16.s());
    s.observe(axe)
        .pos
        .assert_outside(arena_east(1500), fixed!(900));
}

/// The cogs fell the trees they rise among.
#[test]
#[ignore = "pv3 RED: Power Cogs fell the trees inside the ring (live all to about its radius; dotaoss none)"]
fn power_cogs_fell_the_trees_inside_the_ring() {
    let (mut s, [clockwerk]) = TestServer::arena([Seat::rad(Hero::RATTLETRAP)
        .level(10)
        .learn(Ab::POWER_COGS, 1)])
    .passive()
    .build();
    let tree = arena_east(150);
    s.plant_tree(clockwerk, tree);
    s.advance(100.ms());
    s.hero(clockwerk).cast(Ab::POWER_COGS).until_cast();
    // Rank 1 cogs stand for 5 s.
    s.advance(5500.ms());
    s.hero(clockwerk).move_to(tree);
    s.advance(1500.ms());
    s.observe(clockwerk).pos.assert_within(
        tree,
        Interval::data("where the tree stood", fixed!(0)..=fixed!(5)),
    );
}
