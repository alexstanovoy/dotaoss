//! Comprehensive Dota 7.42a (`build 7029`) black-box E2E tests for Brewmaster
//! (`npc_dota_hero_brewmaster`):
//! - Base Universal stats, level growth, L20L (+110 AS)
//! - Q — Thunder Clap (ranks 1..4 mana/CD/damage/slow/duration, Gleipnir, dispel, BKB, Silence)
//! - W — Cinder Brew (ranks 1..4 mana/CD/barrel impact/drench slow/ignite timeline & extension, L15R, L25L fear, Gleipnir, dispel, BKB)
//! - E — Drunken Brawler (Earth/Storm/Fire stances, 3-tap cycle, Silence ignore, Brewed Up +150%, hangover, L10L, L25R, Break)
//! - Innate — Liquid Courage (400 dmg trigger, alternating +30%/-10% MS, level-scaling status resist, Shard +50% MS & active drink on self/ally/BKB)
//! - R — Primal Split (ranks 1..3 mana/CD/Brewlings, L10R/L15L/L20R, return priority & death, Scepter L4 Brewlings + Brewed Up + Cancel, Brewling abilities)

mod dotaoss_only;

use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, HeroId as Hero, StatusFlags as Sf,
    Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::UnitHandle;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    fixed,
};

fn me() -> Seat {
    Seat::rad(Hero::BREWMASTER)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

fn arena_passive<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

// =============================================================================
// 1. Base Universal Stats, Level Growth, and L20L Attack Speed
// =============================================================================

#[test]
fn brewmaster_base_stats_level_growth_and_l20l_attack_speed() {
    let (mut s, [brew, foe]) = arena_passive([me().level(1), lina_at(120).level(1)]);

    // L1 exact build 7029 Universal stats:
    // STR 24 (680 HP), AGI 19 (1 + 19/6 = 4.167 armor), INT 17 (279 mana), MS 310,
    // Universal dmg 26..33 + 0.45*(24+19+17=60) = 53..60.
    s.observe(brew).max_hp.assert_eq(680);
    s.observe(brew).max_mana.assert_eq(279);
    s.observe(brew).move_speed.assert_eq(fixed!(310));
    s.observe(brew).armor.assert_in(Interval::data(
        "L1 armor 1 + 19/6 = 4.167",
        Fixed::from_ratio(410, 100)..=Fixed::from_ratio(424, 100),
    ));
    s.observe(brew)
        .attack_damage
        .assert_in(Interval::data("L1 Universal attack damage 53..60", 53..=60));

    // L10 growth (+3.2 STR, +2.0 AGI, +1.9 INT per level):
    // STR 52.8 (floor 52 -> 1240 HP), AGI 37.0 (7.167 armor), INT 34.1 (floor 34 -> 483 mana).
    s.hero(brew).level(10);
    s.observe(brew).max_hp.assert_eq(1240);
    s.observe(brew).max_mana.assert_eq(483);
    s.observe(brew).armor.assert_in(Interval::data(
        "L10 armor 1 + 37/6 = 7.167",
        Fixed::from_ratio(710, 100)..=Fixed::from_ratio(724, 100),
    ));

    // L20L (+110 AS): strictly more hits / damage over 2.5s vs control without talent.
    s.hero(brew).level(20);
    s.hero(foe)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    let m_ctrl = s.checkpoint();
    s.hero(brew).attack(foe);
    s.advance(2500.ms());
    s.hero(brew).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "L20 control without L20L AS (2-3 hits)",
            160..=300,
        ));

    s.hero(foe).set_pools(100, 100);
    s.hero(brew).talent("special_bonus_attack_speed_110");
    s.advance(100.ms());
    let m_tal = s.checkpoint();
    s.hero(brew).attack(foe);
    s.advance(2500.ms());
    s.hero(brew).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_tal, foe)
        .assert_in(Interval::data("L20 with L20L +110 AS (4 hits)", 320..=480));
}

// =============================================================================
// 2. Q — Thunder Clap
// =============================================================================

#[test]
fn brewmaster_thunder_clap_rank_sweep_gleipnir_dispel_bkb_and_silence() {
    let (mut s, [brew, foe, foe_far]) = arena_passive([
        me().level(10),
        lina_at(250).level(1),
        lina_at(450).level(1), // outside 400+24=424u base, inside 475+24=499u Gleipnir!
    ]);
    s.hero(foe).item("item_vitality_booster");
    s.hero(foe_far).item("item_vitality_booster");

    // R1..R4: mana 100 (from 483 -> 383), CD 18/16/14/12s, magical dmg 80/160/240/320
    // (on L1 Lina 28.5% MR -> 57/114/172/229), MS slow 20/30/40/50% (232/203/174/145),
    // duration 3.5/3.75/4.0/4.25s.
    let ranks: [(u64, i32, i32, u64); 4] = [
        (18, 57, 232, 3500),
        (16, 114, 203, 3750),
        (14, 172, 174, 4000),
        (12, 229, 145, 4250),
    ];
    for (cd_s, want_dmg, want_ms, dur_ms) in ranks {
        s.hero(brew).learn_ability_order(Ab::THUNDER_CLAP);
        s.hero(brew).refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.hero(foe_far).set_pools(100, 100);

        let m = s.checkpoint();
        s.hero(brew)
            .cast(Ab::THUNDER_CLAP)
            .until_effect(foe, Ef::THUNDER_CLAP);
        s.observe(brew)
            .mana
            .assert_in(Interval::data("Thunder Clap 100 mana", 380..=388));
        s.observe(brew)
            .ability(Ab::THUNDER_CLAP)
            .cooldown
            .assert_in(Interval::data(
                "Thunder Clap CD",
                ((cd_s - 1) * 1000).ms()..=(cd_s * 1000).ms(),
            ));
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Thunder Clap magical dmg",
            (want_dmg - 3)..=(want_dmg + 4),
        ));
        s.observe_damage_since(m, foe_far).assert_eq(0);
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Thunder Clap MS slow",
            Fixed::from_int(want_ms - 1)..=Fixed::from_int(want_ms + 1),
        ));

        s.advance((dur_ms - 350).ms());
        s.observe(foe).has_effect(Ef::THUNDER_CLAP).assert_true();
        s.advance(650.ms());
        s.observe(foe).has_effect(Ef::THUNDER_CLAP).assert_false();
        s.observe(foe).move_speed.assert_eq(fixed!(290));
    }

    // Gleipnir widens radius 400 -> 475u, hitting foe_far at 450u; Lotus Orb basic-dispels slow.
    s.hero(brew).item("item_gungir").refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(foe_far).set_pools(100, 100);
    let m_g = s.checkpoint();
    s.hero(brew)
        .cast(Ab::THUNDER_CLAP)
        .until_effect(foe_far, Ef::THUNDER_CLAP);
    s.observe_damage_since(m_g, foe_far)
        .assert_in(Interval::data("Thunder Clap Gleipnir hits 450u", 225..=233));
    s.activate_lotus(foe);
    s.observe(foe).has_effect(Ef::THUNDER_CLAP).assert_false();
    s.wait_effect_end(foe_far, Ef::THUNDER_CLAP);

    // BKB: reduces magical damage by 60% (320 * 0.715 * 0.40 = 92) and applies dormant debuff
    // while suppressing MS slow (Lina stays at 290 MS).
    s.hero(brew).refresh_hero(true, true);
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.wait_status(foe, Sf::DEBUFF_IMMUNE);
    let m_bkb = s.checkpoint();
    s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "Thunder Clap R4 through BKB 60% MR (~92)",
        88..=96,
    ));
    s.observe(foe).has_effect(Ef::THUNDER_CLAP).assert_true();
    s.observe(foe).move_speed.assert_eq(fixed!(290));
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);

    // Silence (Orchid) blocks Thunder Clap.
    s.hero(foe)
        .item("item_orchid")
        .use_item_on("item_orchid", brew);
    s.wait_status(brew, Sf::SILENCED);
    s.hero(brew).refresh_hero(true, true);
    let m_sil = s.checkpoint();
    s.hero(brew).try_cast(Ab::THUNDER_CLAP).allow_rejected();
    s.advance(400.ms());
    s.observe_damage_since(m_sil, foe).assert_eq(0);
}

// =============================================================================
// 3. W — Cinder Brew
// =============================================================================

#[test]
fn brewmaster_cinder_brew_rank_sweep_barrel_ignite_talents_gleipnir_and_dispel() {
    let (mut s, [brew, foe, foe_spill, ally_bb]) = arena_passive([
        me().level(25).skills(&[(Ab::THUNDER_CLAP, 1)]),
        lina_at(350).level(1),
        lina_at(800).level(1), // spill at east(350) -> 450u away: misses base 400u, hits 475u Gleipnir!
        Seat::rad(Hero::BRISTLEBACK)
            .offset(350, 150)
            .level(1)
            .skills(&[(Ab::QUILL_SPRAY, 1)]),
    ]);
    s.hero(foe)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    s.hero(foe_spill).item("item_vitality_booster");

    // R1..R4: mana (50/60/70/80 from L25 819 max), CD (19/17/15/13s),
    // barrel physical impact (40/70/100/130 / 1.21 = 33/58/83/107),
    // drench slow (24/28/32/36% -> 220/209/197/186), ignite burn (75/150/225/300 * 0.715 = 54/107/161/215).
    let ranks: [(i32, u64, i32, i32, i32); 4] = [
        (50, 19, 33, 220, 54),
        (60, 17, 58, 209, 107),
        (70, 15, 83, 197, 161),
        (80, 13, 107, 186, 215),
    ];
    for (idx, (mana_cost, cd_s, impact_dmg, slow_ms, burn_dmg)) in ranks.into_iter().enumerate() {
        s.hero(brew).learn_ability_order(Ab::CINDER_BREW);
        s.hero(brew).refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.hero(foe_spill).set_pools(100, 100);

        let m_imp = s.checkpoint();
        s.hero(brew)
            .cast_on(Ab::CINDER_BREW, arena_east(350))
            .until_cast();
        // Barrel travels 350u at 950u/s (~370ms): wait 500ms so both 350u drench AND 75u barrel core impact finish!
        s.advance(500.ms());
        s.observe(brew).mana.assert_in(Interval::data(
            "Cinder Brew mana cost",
            (819 - mana_cost - 3)..=(819 - mana_cost + 8),
        ));
        s.observe(brew)
            .ability(Ab::CINDER_BREW)
            .cooldown
            .assert_in(Interval::data(
                "Cinder Brew CD",
                ((cd_s - 1) * 1000).ms()..=(cd_s * 1000).ms(),
            ));
        s.observe(foe).has_effect(Ef::CINDER_BREW).assert_true();
        s.observe_damage_since(m_imp, foe).assert_in(Interval::data(
            "Cinder Brew barrel physical impact damage",
            (impact_dmg - 3)..=(impact_dmg + 4),
        ));
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Cinder Brew drench MS slow",
            Fixed::from_int(slow_ms - 2)..=Fixed::from_int(slow_ms + 2),
        ));
        s.observe(foe_spill)
            .has_effect(Ef::CINDER_BREW)
            .assert_false();

        // Physical spell damage (L1 Quill Spray) must NOT ignite Cinder Brew: wait 200ms for Quill ring to land,
        // then verify 0 burn damage over the next 900ms!
        if idx == 0 {
            s.hero(ally_bb).cast(Ab::QUILL_SPRAY).until_cast();
            s.advance(200.ms());
            let m_phys = s.checkpoint();
            s.advance(900.ms());
            s.observe_damage_since(m_phys, foe).assert_eq(0);
        }

        // Magical Thunder Clap R1 (80 * 0.715 = 57) ignites Cinder Brew & extends duration by +3s (to ~8s).
        let m_ign = s.checkpoint();
        s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
        // Timeline: past base 5s (5.8s from barrel impact), Cinder Brew is STILL active thanks to +3s extension!
        s.advance(5400.ms());
        s.observe(foe).has_effect(Ef::CINDER_BREW).assert_true();
        s.wait_effect_end(foe, Ef::CINDER_BREW);
        s.advance(100.ms());
        s.observe_damage_since(m_ign, foe).assert_in(Interval::data(
            "Cinder Brew ignite total magical damage + R1 Clap",
            (57 + burn_dmg - 8)..=(57 + burn_dmg + 8),
        ));
    }

    // L15R (+40% duration -> 7s+3s=10s & +40% ignite dmg -> 420 * 0.715 = 300),
    // L25L (1.5s Fear on ignite), Gleipnir (+75 spill radius -> hits foe_spill at 450u),
    // and Lotus Orb basic dispel clears Cinder Brew.
    s.hero(brew)
        .talent("special_bonus_unique_brewmaster_5")
        .talent("special_bonus_unique_brewmaster_4")
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(350)).set_pools(100, 100);
    s.hero(foe_spill).set_pools(100, 100);

    s.hero(brew)
        .cast_on(Ab::CINDER_BREW, arena_east(350))
        .until_cast();
    s.advance(500.ms());
    s.observe(foe_spill)
        .has_effect(Ef::CINDER_BREW)
        .assert_true();
    s.activate_lotus(foe_spill);
    s.observe(foe_spill)
        .has_effect(Ef::CINDER_BREW)
        .assert_false();

    let m_tal = s.checkpoint();
    s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
    // L25L Fear pushes foe away from Brewmaster (east of east(350)) for 1.5s!
    s.advance(900.ms());
    s.observe(foe).pos.assert_outside(ARENA_WEST, fixed!(420));
    s.wait_effect_end(foe, Ef::CINDER_BREW);
    s.advance(100.ms());
    s.observe_damage_since(m_tal, foe).assert_in(Interval::data(
        "L15R +40% Cinder Brew ignite (300) + R1 Clap (57)",
        345..=370,
    ));
}

#[test]
fn brewmaster_cinder_brew_barrel_impact_and_dormant_douse_through_bkb() {
    let (mut s, [brew, foe_ctrl, foe_bkb]) = arena_passive([
        me().level(10).skills(&[(Ab::CINDER_BREW, 4)]),
        lina_at(300).level(1),
        Seat::dire(Hero::LINA).offset(300, 200).level(1),
    ]);

    // Control: R4 barrel hits non-BKB Lina at east(300) for ~107 Physical damage + douses.
    let m_ctrl = s.checkpoint();
    s.hero(brew)
        .cast_on(Ab::CINDER_BREW, arena_east(300))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_ctrl, foe_ctrl)
        .assert_in(Interval::data(
            "Control: Cinder Brew R4 physical barrel impact (~107)",
            103..=112,
        ));
    s.observe(foe_ctrl)
        .has_effect(Ef::CINDER_BREW)
        .assert_true();

    // BKB: R4 Physical barrel impact (~107) pierces BKB AND applies dormant Cinder Brew (MS stays 290).
    s.hero(brew).refresh_hero(true, true);
    s.hero(foe_bkb)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.wait_status(foe_bkb, Sf::DEBUFF_IMMUNE);
    let m_bkb = s.checkpoint();
    s.hero(brew)
        .cast_on(Ab::CINDER_BREW, arena_offset(300, 200))
        .until_cast();
    s.advance(550.ms());
    s.observe_damage_since(m_bkb, foe_bkb)
        .assert_in(Interval::data(
            "Cinder Brew R4 physical barrel pierces BKB (~107)",
            103..=112,
        ));
    s.observe(foe_bkb).has_effect(Ef::CINDER_BREW).assert_true();
    s.observe(foe_bkb).move_speed.assert_eq(fixed!(290));
}

// =============================================================================
// 4. E — Drunken Brawler (Stances, Brewed Up, Hangover, Talents, Silence, Break)
// =============================================================================

#[test]
fn brewmaster_drunken_brawler_stances_brewed_up_hangover_talents_silence_and_break() {
    let (mut s, [brew, foe]) = arena_passive([
        me().level(25)
            .skills(&[(Ab::THUNDER_CLAP, 1), (Ab::CINDER_BREW, 1)]),
        lina_at(200).level(7).skills(&[(Ab::DRAGON_SLAVE, 4)]),
    ]);

    // L25 Brew base armor: 1 + (19 + 24*2)/6 = 12.167, base MS = 310.
    s.observe(brew).armor.assert_in(Interval::data(
        "L25 base armor before Drunken Brawler (12.17)",
        Fixed::from_ratio(1205, 100)..=Fixed::from_ratio(1228, 100),
    ));

    // Learn Drunken Brawler R1..R4 -> starts in Earth (+3/5/7/9 armor, +8/12/16/20% MR).
    let earth_armor: [i32; 4] = [3, 5, 7, 9];
    for add in earth_armor {
        s.hero(brew).learn_ability_order(Ab::DRUNKEN_BRAWLER);
        s.advance(100.ms());
        s.observe(brew).armor.assert_in(Interval::data(
            "Earth Stance bonus armor",
            Fixed::from_ratio((12 + add) * 100 + 5, 100)
                ..=Fixed::from_ratio((12 + add) * 100 + 28, 100),
        ));
    }

    // Cycle Earth -> Storm (+10% MS -> 341) -> Fire (+40 AS, MS 310) -> Earth (armor 21.17),
    // even while Silenced (IGNORE_SILENCE)!
    s.hero(foe)
        .item("item_orchid")
        .use_item_on("item_orchid", brew);
    s.wait_status(brew, Sf::SILENCED);
    s.hero(brew).cast(Ab::DRUNKEN_BRAWLER);
    s.advance(150.ms());
    s.observe(brew).move_speed.assert_eq(fixed!(341)); // Storm +10%
    s.hero(brew).cast(Ab::DRUNKEN_BRAWLER);
    s.advance(150.ms());
    s.observe(brew).move_speed.assert_eq(fixed!(310)); // Fire
    s.hero(brew).cast(Ab::DRUNKEN_BRAWLER);
    s.advance(150.ms());
    s.observe(brew).armor.assert_in(Interval::data(
        "3 taps return to Earth (+9 -> 21.17)",
        Fixed::from_ratio(2105, 100)..=Fixed::from_ratio(2128, 100),
    ));
    s.wait_status_end(brew, Sf::SILENCED);

    // Break does NOT strip Drunken Brawler's active Earth stance armor (stays 21.17 in Dota 7029 & dotaoss).
    s.hero(foe)
        .item("item_silver_edge")
        .use_item("item_silver_edge")
        .until_effect(foe, Ef::SILVER_EDGE_INVIS);
    s.hero(foe).attack(brew);
    s.wait_status(brew, Sf::BROKEN);
    s.hero(foe).stop();
    s.advance(100.ms());
    s.observe(brew).armor.assert_in(Interval::data(
        "Earth Stance armor persists through Break (21.17)",
        Fixed::from_ratio(2105, 100)..=Fixed::from_ratio(2128, 100),
    ));
    s.wait_status_end(brew, Sf::BROKEN);

    // Brewed Up (+150% = 2.5x): casting Thunder Clap boosts Earth armor +9 -> +22.5 (12.17 + 22.5 = 34.67)
    // for 5s; casting Cinder Brew extends it by +2s (7s total); followed by 9s hangover!
    s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
    s.advance(100.ms());
    s.observe(brew).armor.assert_in(Interval::data(
        "Brewed Up Earth armor 12.17 + 22.5 = 34.67",
        Fixed::from_ratio(3455, 100)..=Fixed::from_ratio(3478, 100),
    ));
    s.advance(2000.ms());
    s.hero(brew)
        .cast_on(Ab::CINDER_BREW, arena_east(350))
        .until_cast();
    s.advance(3800.ms()); // ~6.1s from start: past base 5s, still Brewed Up!
    s.observe(brew).armor.assert_in(Interval::data(
        "Extended Brewed Up still active at ~6.1s",
        Fixed::from_ratio(3455, 100)..=Fixed::from_ratio(3478, 100),
    ));
    s.advance(1500.ms()); // ~7.6s: Brewed Up ended, now in 9s hangover!
    s.observe(brew).armor.assert_in(Interval::data(
        "Brewed Up expired -> base Earth 21.17",
        Fixed::from_ratio(2105, 100)..=Fixed::from_ratio(2128, 100),
    ));
    // During 9s hangover, casting Thunder Clap does NOT trigger Brewed Up!
    s.hero(brew).refresh_hero(true, true);
    s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
    s.advance(100.ms());
    s.observe(brew).armor.assert_in(Interval::data(
        "Hangover prevents re-triggering Brewed Up",
        Fixed::from_ratio(2105, 100)..=Fixed::from_ratio(2128, 100),
    ));

    // Wait out remaining 9s hangover, then verify L10L (+2s Brewed Up -> 7s) & L25R (+50% stance -> +13.5 base / +33.75 Brewed Up)!
    s.advance(9500.ms());
    s.hero(brew)
        .talent("special_bonus_unique_brewmaster_brewed_up_duration")
        .talent("special_bonus_unique_brewmaster_drunken_brawler_stance_bonus")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(brew).armor.assert_in(Interval::data(
        "L25R +50% base Earth armor (25.67)",
        Fixed::from_ratio(2555, 100)..=Fixed::from_ratio(2578, 100),
    ));
    s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
    s.advance(100.ms());
    s.observe(brew).armor.assert_in(Interval::data(
        "L25R Brewed Up Earth armor (45.92)",
        Fixed::from_ratio(4580, 100)..=Fixed::from_ratio(4605, 100),
    ));
    s.advance(6000.ms()); // L10L extends base Brewed Up from 5s to 7s -> still active at 6.1s!
    s.observe(brew).armor.assert_in(Interval::data(
        "L10L +2s Brewed Up still active at 6.1s",
        Fixed::from_ratio(4580, 100)..=Fixed::from_ratio(4605, 100),
    ));
}

#[test]
fn brewmaster_drunken_brawler_fire_stance_crits_persist_through_break() {
    let (mut s, [brew, foe]) = arena_passive([
        me().level(25).skills(&[(Ab::DRUNKEN_BRAWLER, 4)]),
        lina_at(120).level(1),
    ]);
    // L25R (+50% stance -> 270% Fire crit) + 4x Moon Shard (max 700 AS -> ~14 hits in 3.5s).
    s.hero(brew)
        .talent("special_bonus_unique_brewmaster_drunken_brawler_stance_bonus")
        .item("item_moon_shard")
        .item("item_moon_shard")
        .item("item_moon_shard")
        .item("item_moon_shard");
    // Switch Earth -> Storm -> Fire (2 casts).
    s.hero(brew).cast(Ab::DRUNKEN_BRAWLER);
    s.advance(100.ms());
    s.hero(brew).cast(Ab::DRUNKEN_BRAWLER);
    s.advance(100.ms());

    s.hero(foe)
        .item("item_heart")
        .item("item_heart")
        .item("item_heart")
        .item("item_heart")
        .item("item_silver_edge");

    // Control (PASS in both): 3.5s unbroken in L25R Fire stance (~14 hits with 20% PRD 270% crits -> ~1850..2550 dmg).
    // (14 non-crits alone at L25 dmg ~126 / 1.21 = 104/hit would be only ~1456 dmg!)
    let m_ctrl = s.checkpoint();
    s.hero(brew).attack(foe);
    s.advance(3500.ms());
    s.hero(brew).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control: L25R Fire stance unbroken 3.5s includes 270% crits (>1750)",
            1750..=2700,
        ));

    // Apply Silver Edge Break (4.0s duration): Drunken Brawler is NOT breakable in Dota 7029,
    // so Fire stance still procs 270% crits (>1750 dmg; ~1450 without one).
    s.hero(foe).set_pools(100, 100);
    s.hero(foe)
        .use_item("item_silver_edge")
        .until_effect(foe, Ef::SILVER_EDGE_INVIS);
    s.hero(foe).attack(brew);
    s.wait_status(brew, Sf::BROKEN);
    s.hero(foe).stop();

    let m_brk = s.checkpoint();
    s.hero(brew).attack(foe);
    s.advance(3500.ms());
    s.hero(brew).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_brk, foe).assert_in(Interval::data(
        "L25R Fire stance crits persist through Break in Dota 7029 (>1750)",
        1750..=2700,
    ));
}

// =============================================================================
// 5. Innate — Liquid Courage & Aghanim's Shard
// =============================================================================

#[test]
fn brewmaster_liquid_courage_innate_trigger_toggle_status_resist_and_shard() {
    let (mut s, [brew, ally, bane, lion]) = arena_passive([
        me().level(30),
        Seat::rad(Hero::SVEN).east(-300).level(1), // L1 Sven: 680 HP, 325 MS
        Seat::dire(Hero::BANE)
            .east(300)
            .level(18)
            .skills(&[(Ab::BRAIN_SAP, 4)]),
        Seat::dire(Hero::LION)
            .east(450)
            .level(7)
            .skills(&[(Ab::EARTH_SPIKE, 4)]), // 2.6s stun
    ]);

    // 1. Passive trigger on >= 400 damage within 7s (2x R4 Brain Sap = 600 Pure dmg).
    // Alternating MS every 1s: +30% (403) -> -10% (279) -> +30% (403) -> ... for 5s.
    // L30 status resistance: 10% + 30*0.5% = 25% -> Lion 2.6s Earth Spike compressed to 1.95s!
    s.hero(bane).cast_on(Ab::BRAIN_SAP, brew).until_cast();
    s.advance(150.ms());
    s.observe(brew).move_speed.assert_eq(fixed!(310)); // 300 < 400 threshold -> no trigger yet!

    s.hero(bane)
        .refresh_hero(true, true)
        .cast_on(Ab::BRAIN_SAP, brew)
        .until_cast();
    s.advance(200.ms());
    s.observe(brew).move_speed.assert_eq(fixed!(403)); // +30%
    s.advance(1000.ms());
    s.observe(brew).move_speed.assert_eq(fixed!(279)); // -10%
    s.advance(1000.ms());
    s.observe(brew).move_speed.assert_eq(fixed!(403)); // +30%

    // Verify 25% status resistance compresses Lion R4 Earth Spike (2.6s * 0.75 = 1.95s):
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, brew);
    s.wait_status(brew, Sf::STUNNED);
    s.advance(1600.ms());
    s.observe(brew).stunned.assert_true();
    s.advance(650.ms());
    s.observe(brew).stunned.assert_false();
    s.advance(1200.ms()); // past 5s trigger duration -> MS returns to 310!
    s.observe(brew).move_speed.assert_eq(fixed!(310));

    // 2. Shard: active cast on ally (50 mana, 15s CD, 800 range, 1000 speed projectile):
    // grants +50% max MS (325*1.5=487.5), -10% min MS (292.5), 25% SR, and +3%/s max HP regen for 5s!
    s.hero(brew).shard().refresh_hero(true, true);
    s.hero(ally).set_pools(50, 100); // 340 / 680 HP
    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, ally).until_cast();
    s.observe(brew)
        .ability(Ab::LIQUID_COURAGE)
        .cooldown
        .assert_in(Interval::data(
            "Shard Liquid Courage 15s CD",
            13.5.s()..=15.0.s(),
        ));
    // 300u at 1000u/s = 300ms flight -> wait 450ms for landing!
    s.advance(450.ms());
    s.observe(ally).move_speed.assert_in(Interval::data(
        "Shard Liquid Courage ally +50% MS (487.5)",
        Fixed::from_ratio(486, 1)..=Fixed::from_ratio(489, 1),
    ));
    s.advance(1000.ms());
    s.observe(ally).move_speed.assert_in(Interval::data(
        "Shard Liquid Courage ally -10% MS (292.5)",
        Fixed::from_ratio(291, 1)..=Fixed::from_ratio(294, 1),
    ));
    s.advance(1000.ms());
    // Over ~2.15s: 3%/s of 680 = 20.4/s -> ~44 HP + base regen (~6) -> ~390 HP.
    s.observe(ally).hp.assert_in(Interval::data(
        "Shard Liquid Courage +3%/s max HP regen on ally over 2.15s",
        380..=408,
    ));
    s.advance(3200.ms());
    s.observe(ally).move_speed.assert_eq(fixed!(325));

    // Refuses enemy hero; reaches BKB ally cleanly.
    s.hero(brew).refresh_hero(true, true);
    s.hero(brew)
        .try_cast_on(Ab::LIQUID_COURAGE, bane)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(bane).move_speed.assert_eq(fixed!(305));

    s.hero(ally)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.wait_status(ally, Sf::DEBUFF_IMMUNE);
    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, ally).until_cast();
    s.advance(450.ms());
    s.observe(ally).move_speed.assert_in(Interval::data(
        "Shard Liquid Courage reaches BKB ally (+50% MS -> 487.5)",
        Fixed::from_ratio(486, 1)..=Fixed::from_ratio(489, 1),
    ));
}

// =============================================================================
// 6. R — Primal Split, Brewlings, Talents, Scepter, and Brewling Abilities
// =============================================================================

#[test]
fn brewmaster_primal_split_brewlings_and_all_dead_kills_brewmaster() {
    let (mut s, [brew, foe]) = arena_passive([
        me().level(20)
            .skills(&[(Ab::PRIMAL_SPLIT, 1), (Ab::DRUNKEN_BRAWLER, 4)]),
        lina_at(800).level(1),
    ]);

    // R1 Primal Split: spawns Earth (1400 HP), Storm (1000 HP), Fire (1300 HP).
    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    let earth1 = s.summoned_by_template(brew, "npc_dota_brewmaster_earth_1", 0);
    let storm1 = s.summoned_by_template(brew, "npc_dota_brewmaster_storm_1", 0);
    let fire1 = s.summoned_by_template(brew, "npc_dota_brewmaster_fire_1", 0);
    s.observe(earth1).max_hp.assert_eq(1400);
    s.observe(storm1).max_hp.assert_eq(1000);
    s.observe(fire1).max_hp.assert_eq(1300);

    // Losing all 3 Brewlings kills Brewmaster.
    s.hero(foe).damage_on(earth1, 1000, Dk::Pure);
    s.hero(foe).damage_on(earth1, 1000, Dk::Pure);
    s.hero(foe).damage_on(storm1, 1000, Dk::Pure);
    s.hero(foe).damage_on(fire1, 1000, Dk::Pure);
    s.hero(foe).damage_on(fire1, 1000, Dk::Pure);
    s.advance(300.ms());
    s.observe(brew).alive.assert_false();
}

#[test]
fn brewmaster_primal_split_r3_talents_scepter_l4_and_cancel() {
    let (mut s, [brew, _foe]) = arena_passive([
        me().level(20)
            .skills(&[(Ab::PRIMAL_SPLIT, 3), (Ab::DRUNKEN_BRAWLER, 4)]),
        lina_at(900).level(1),
    ]);
    // Add Scepter via item() + train L10R (+10 dmg), L15L (+600 HP), L20R (-12s Primal Split CD -> 108s).
    s.hero(brew)
        .item("item_ultimate_scepter")
        .talent("special_bonus_unique_brewmaster_2")
        .talent("special_bonus_unique_brewmaster")
        .talent("special_bonus_unique_brewmaster_primal_split_cooldown")
        .refresh_hero(true, true);

    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    // Scepter upgrades R3 Brewlings to Level 4:
    // Earth L4 = 3800 + 600 (L15L) = 4400 HP, Storm L4 = 2500 + 600 = 3100 HP, Fire L4 = 1750 + 600 = 2350 HP.
    let earth4 = s.summoned_by_template(brew, "npc_dota_brewmaster_earth_4", 0);
    let storm4 = s.summoned_by_template(brew, "npc_dota_brewmaster_storm_4", 0);
    let fire4 = s.summoned_by_template(brew, "npc_dota_brewmaster_fire_4", 0);
    s.observe(earth4).max_hp.assert_eq(4400);
    s.observe(storm4).max_hp.assert_eq(3100);
    s.observe(fire4).max_hp.assert_eq(2350);

    // Scepter grants Brewlings Brewed Up Drunken Brawler bonuses:
    // Earth L4 base armor 9 + Brewed Up Earth (+22.5) = 31.5; Storm L4 MS 350 * 1.25 = 437.5.
    s.observe(earth4).armor.assert_in(Interval::data(
        "Scepter Earth L4 armor 9 + Brewed Up 22.5 = 31.5",
        Fixed::from_ratio(313, 10)..=Fixed::from_ratio(317, 10),
    ));
    s.observe(storm4).move_speed.assert_in(Interval::data(
        "Scepter Storm L4 MS 350 * 1.25 = 437.5",
        Fixed::from_ratio(436, 1)..=Fixed::from_ratio(439, 1),
    ));

    // Scepter PRIMAL_SPLIT_CANCEL starts on 3s CD -> wait 3.2s then cancel early!
    s.advance(3200.ms());
    s.unit(earth4).cast(Ab::PRIMAL_SPLIT_CANCEL);
    s.advance(300.ms());
    s.observe(brew).alive.assert_true();
    s.observe(brew)
        .ability(Ab::PRIMAL_SPLIT)
        .cooldown
        .assert_in(Interval::data(
            "L20R R3 Primal Split CD 108s (~104s left)",
            101.s()..=108.s(),
        ));
}

#[test]
fn brewmaster_brewling_abilities_boulder_cyclone_dispel_windwalk_and_immolation() {
    let (mut s, [brew, foe, foe2]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::PRIMAL_SPLIT, 3), (Ab::DRUNKEN_BRAWLER, 4)]),
        lina_at(650).level(1), // >600u acquisition range, inside 800u Hurl Boulder range!
        lina_at(850).level(1),
    ]);
    s.hero(foe)
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    s.hero(foe2).item("item_vitality_booster");

    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    let earth = s.summoned_by_template(brew, "npc_dota_brewmaster_earth_3", 0);
    let storm = s.summoned_by_template(brew, "npc_dota_brewmaster_storm_3", 0);
    let fire = s.summoned_by_template(brew, "npc_dota_brewmaster_fire_3", 0);
    s.unit(earth).hold();
    s.unit(storm).hold();
    s.unit(fire).hold();

    // 1. Earth Hurl Boulder (R3: 150 magic dmg * 0.715 = 107, 1.6s stun, 800u range).
    let m_b = s.checkpoint();
    s.unit(earth).cast_on(Ab::HURL_BOULDER, foe);
    s.wait_status(foe, Sf::STUNNED);
    s.unit(earth).hold();
    s.observe_damage_since(m_b, foe).assert_in(Interval::data(
        "R3 Hurl Boulder 150 magic on L1 Lina (~107)",
        103..=112,
    ));
    s.wait_status_end(foe, Sf::STUNNED);

    // 2. Storm Cyclone (R3: 4.5s invulnerable cyclone + 75 magic landing dmg = 54 on L1 Lina).
    s.unit(storm).at(arena_east(400)).hold();
    let m_cyc = s.checkpoint();
    s.unit(storm)
        .cast_on(Ab::STORM_CYCLONE, foe2)
        .until_effect(foe2, Ef::STORM_CYCLONE);
    // Move Storm west out of 600u acquisition range so it does not auto-attack during Cyclone / Wind Walk!
    s.unit(storm).at(arena_east(-200)).hold();
    s.observe(foe2).invulnerable.assert_true();
    s.wait_effect_end(foe2, Ef::STORM_CYCLONE);
    s.advance(100.ms());
    s.observe_damage_since(m_cyc, foe2)
        .assert_in(Interval::data(
            "R3 Storm Cyclone 75 magic landing dmg (~54)",
            50..=58,
        ));

    // 3. Storm Wind Walk (R3: +45% MS + Storm Stance +10% MS = 350*1.55 = 542.5, 0.6s fade).
    s.unit(storm).cast(Ab::WIND_WALK);
    s.advance(800.ms());
    s.observe(storm).invisible.assert_true();
    s.observe(storm).move_speed.assert_in(Interval::data(
        "R3 Storm Wind Walk +45% + Storm Stance +10% MS (542.5)",
        Fixed::from_ratio(540, 1)..=Fixed::from_ratio(545, 1),
    ));

    // 4. Fire Permanent Immolation (R3: 75 magic DPS in 250u -> ~54/s on L1 Lina):
    // Place Fire 210u from foe (inside 250u Immolation radius, outside 150u melee range while holding!).
    s.unit(fire).at(arena_offset(650, 210)).hold();
    let m_imm = s.checkpoint();
    s.advance(2200.ms());
    s.observe_damage_since(m_imm, foe).assert_in(Interval::data(
        "R3 Fire Permanent Immolation 2s burn (~107)",
        95..=170,
    ));
}

#[test]
fn brewmaster_brewling_dispel_magic_earth_element_and_return_priority() {
    let (mut s, [brew, foe_brew, foe_lycan]) = arena_passive([
        me().level(18).skills(&[(Ab::PRIMAL_SPLIT, 1)]),
        Seat::dire(Hero::BREWMASTER)
            .east(650)
            .level(7)
            .skills(&[(Ab::THUNDER_CLAP, 4)]),
        Seat::dire(Hero::LYCAN)
            .east(800)
            .level(1)
            .skills(&[(Ab::SUMMON_WOLVES, 1)]),
    ]);

    // Summon R1 enemy Lycan wolf (visible, 300 HP) at east(600) (>150u from Earth at east(420) so no melee attack!).
    s.hero(foe_lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let wolf = s.summoned(foe_lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf1", 0);
    s.unit(wolf).at(arena_east(600)).hold();

    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    let earth = s.summoned_by_template(brew, "npc_dota_brewmaster_earth_1", 0);
    let storm = s.summoned_by_template(brew, "npc_dota_brewmaster_storm_1", 0);
    let fire = s.summoned_by_template(brew, "npc_dota_brewmaster_fire_1", 0);
    s.unit(earth).hold();
    s.unit(storm).hold();
    s.unit(fire).hold();

    // 1. Earth Element: 60% MR (320 R4 Thunder Clap * 0.40 = 128 magic dmg) & 80% slow resist
    // (50% Thunder Clap slow reduced to 10%: 330 * 0.9 = 297 MS!).
    s.unit(earth).at(arena_east(420)).hold();
    let m_ee = s.checkpoint();
    s.hero(foe_brew)
        .cast(Ab::THUNDER_CLAP)
        .until_effect(earth, Ef::THUNDER_CLAP);
    s.observe_damage_since(m_ee, earth)
        .assert_in(Interval::data(
            "Earth Element 60% MR vs 320 Clap (~128)",
            122..=134,
        ));
    s.observe(earth).move_speed.assert_in(Interval::data(
        "Earth Element 80% slow resist: 50% slow -> 10% (297 MS)",
        Fixed::from_int(295)..=Fixed::from_int(299),
    ));

    // 2. Storm Dispel Magic: 600 AoE basic dispel clears Thunder Clap off Earth AND kills 500 HP enemy wolf (1000 summon dmg)!
    s.unit(storm).at(arena_east(200)).hold();
    s.unit(storm)
        .cast_on(Ab::DISPEL_MAGIC, arena_east(460))
        .until_cast();
    s.advance(200.ms());
    s.observe(earth).has_effect(Ef::THUNDER_CLAP).assert_false();
    s.observe(wolf).alive.assert_false();

    // 3. Return priority (Earth > Storm > Fire): kill Earth, place Storm at east(-250) and Fire at east(100),
    // wait for R1 16s split expiry -> Brewmaster returns alive at Storm's position!
    s.unit(storm).at(arena_east(-250)).hold();
    s.unit(fire).at(arena_east(100)).hold();
    s.unit(earth).damage(1000, Dk::Pure);
    s.unit(earth).damage(1000, Dk::Pure);
    s.advance(16.s());
    s.observe(brew).alive.assert_true();
    s.observe(brew).pos.assert_within(
        arena_east(-250),
        Interval::data(
            "Returns at Storm position after Earth dies",
            fixed!(0)..=fixed!(120),
        ),
    );
}

// =============================================================================
// 8. Meta-review probes: Primal Split death, Aegis and XP rules
// =============================================================================

/// Losing every Brewling kills a split Brewmaster, but an Aegis reincarnates him (5s).
#[test]
fn brewmaster_aegis_reincarnates_brewmaster_after_last_brewling_falls() {
    let (mut s, [brew, foe]) = arena_passive([
        me().level(10)
            .skills(&[(Ab::PRIMAL_SPLIT, 1)])
            .item("item_aegis"),
        lina_at(800).level(1),
    ]);
    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    let earth = s.summoned_by_template(brew, "npc_dota_brewmaster_earth_1", 0);
    let storm = s.summoned_by_template(brew, "npc_dota_brewmaster_storm_1", 0);
    let fire = s.summoned_by_template(brew, "npc_dota_brewmaster_fire_1", 0);
    s.hero(foe).damage_on(earth, 1000, Dk::Pure);
    s.hero(foe).damage_on(earth, 1000, Dk::Pure);
    s.hero(foe).damage_on(storm, 1000, Dk::Pure);
    s.hero(foe).damage_on(fire, 1000, Dk::Pure);
    s.hero(foe).damage_on(fire, 1000, Dk::Pure);
    s.advance(1.s());
    s.observe(brew).alive.assert_false();
    s.advance(4.5.s());
    s.observe(brew).alive.assert_true();
    s.observe(brew).item("item_aegis").has.assert_false();
}

/// A creep killed by a Storm Brewling pays the split Brewmaster its XP once (an L1 melee lane creep:
/// `BountyXP = 57`), not once per Brewling standing beside it. (Live Dota reads 58: the oracle's
/// post-horn game adds its 1 XP / 1.2s passive trickle, which the arena does not run.)
#[test]
fn brewmaster_split_earns_creep_xp_once_from_a_brewling_kill() {
    let (mut s, [brew, foe]) = arena_passive([
        me().level(6).skills(&[(Ab::PRIMAL_SPLIT, 1)]),
        lina_at(1400).level(1),
    ]);
    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    let earth = s.summoned_by_template(brew, "npc_dota_brewmaster_earth_1", 0);
    let storm = s.summoned_by_template(brew, "npc_dota_brewmaster_storm_1", 0);
    let fire = s.summoned_by_template(brew, "npc_dota_brewmaster_fire_1", 0);
    s.unit(earth).hold();
    s.unit(fire).hold();
    s.unit(storm).hold();
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(250));
    s.advance(100.ms());
    s.unit(creep).hold();
    s.hero(foe).damage_on(creep, 530, Dk::Pure);
    let xp_before = s.observe(brew).xp;
    s.unit(storm).attack(creep).until_death_of(creep);
    s.unit(storm).hold();
    s.advance(100.ms());
    let xp_after = s.observe(brew).xp;
    (xp_after - xp_before).assert_eq(57);
}

/// [Track 2 / Run #1 C0075, C0181] Brewmaster Primal Split hidden body sets `stunned` and NOT `invisible`.
///
/// - Dota `7.42a`: Brewmaster's hidden body during Primal Split has `stunned=true, invulnerable=true, invisible=false`.
/// - `DotaOSS`: omits `stunned` and sets `invisible=true`.
/// - Root cause: `crates/dotaoss_server/src/game/systems/brewmaster.rs` + `stats.rs:3653`.
#[test]
fn dotaoss_bug_brewmaster_primal_split_sets_stunned_not_invisible() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [brew, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_brewmaster"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("brewmaster_primal_split"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(brew).cast(ab("brewmaster_primal_split"));
    s.advance(1.2.s());

    let obs = s.observe(brew);
    obs.invulnerable.assert_true();
    obs.stunned.assert_true();
    obs.invisible.assert_false();
}

/// [Track 2 / Run #1 C0072] Brewmaster Drunken Brawler stance toggle must NOT trigger Brewed Up.
///
/// - Dota `7.42a`: toggling `brewmaster_drunken_brawler` once from Earth to Storm stance grants
///   normal 1x Storm MS (+10% -> 341 MS) without activating Brewed Up.
/// - `DotaOSS`: `cast.rs:482` treats stance toggle as a spell cast and triggers `Brewed Up` (3x Storm
///   stance -> +30% MS = 403 MS).
/// - Root cause: `crates/dotaoss_server/src/game/systems/cast.rs:482`.
#[test]
fn dotaoss_bug_brewmaster_drunken_brawler_toggle_does_not_trigger_brewed_up() {
    use dotaoss_proto::Fixed;
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [brew, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_brewmaster"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("brewmaster_drunken_brawler"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(brew).cast(ab("brewmaster_drunken_brawler"));
    s.advance(0.3.s());

    // Dota 7.42a: 1x Storm stance (+10% MS = 341). DotaOSS triggers Brewed Up (3x = 403 MS).
    s.observe(brew).move_speed.assert_eq(Fixed::from_int(341));
}

#[test]
fn liquid_courage_shows_the_cooldown_of_its_trigger() {
    // Dota 7029: `GetCooldownTimeRemaining` is 14.8 at 0.2 s after the trigger.
    let (mut s, [brew, foe]) = arena_passive([me().level(20), lina_at(600)]);
    s.hero(foe).hit(brew, 450, Dk::Pure);
    s.advance(200.ms());
    // Control: it has triggered, with 30% more speed.
    s.observe(brew).move_speed.assert_eq(Fixed::from_int(403));
    s.observe(brew)
        .ability(Ab::LIQUID_COURAGE)
        .cooldown
        .assert_in(Interval::data(
            "15 s from the hit, at most 0.3 s ago",
            14.7.s()..=15.s(),
        ));
}

#[test]
fn brewmaster_primal_split_is_invulnerable_during_split_delay() {
    let (mut s, [brew, foe]) = arena_passive([
        me().level(18).skills(&[(Ab::PRIMAL_SPLIT, 3)]),
        lina_at(350).level(18),
    ]);
    s.hero(brew).set_vitals(Some(800), None);
    // Positive control: Brewmaster starts alive at 800 HP.
    s.observe(brew).alive.assert_true();
    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    // 0.2 s into the 0.6 s split delay: live has `modifier_brewmaster_primal_split_delay`
    // (invulnerable and out of game). Deal 1000 pure damage (> 800 HP).
    s.advance(200.ms());
    s.hero(foe).hit(brew, 1000, Dk::Pure);
    s.advance(100.ms());
    s.observe(brew).alive.assert_true();
    s.observe(brew).hp.assert_in(Interval::data(
        "0 damage taken during 0.6 s split delay",
        780..=830,
    ));
}

#[test]
fn brewmaster_scepter_brewlings_brewed_up_ends_after_5s() {
    let (mut s, [brew, _]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::DRUNKEN_BRAWLER, 4), (Ab::PRIMAL_SPLIT, 3)]),
        lina_at(900),
    ]);
    s.hero(brew)
        .item("item_ultimate_scepter")
        .refresh_hero(true, true);
    s.advance(200.ms());
    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    let earth = s.summoned_by_template(brew, "npc_dota_brewmaster_earth_4", 0);
    s.unit(earth).hold();

    // Positive control: early in Scepter Primal Split (< 5 s), Earth Brewling is Brewed Up
    // (L4 Earth base 9 + 2.5x R4 Earth armor 22.5 = 31.5 armor).
    s.advance(1.s());
    s.observe(earth).armor.assert_in(Interval::data(
        "Scepter Earth Brewling Brewed Up early (~31.5 armor)",
        Fixed::from_ratio(30, 1)..=Fixed::from_ratio(33, 1),
    ));

    // After 5 s Brewed Up ends and Hangover starts: Earth drops back to 1x stance armor
    // (base 9 + 9 = 18 armor); dotaoss holds it permanently at 31.5.
    s.advance(5.5.s());
    s.observe(earth).armor.assert_in(Interval::data(
        "Scepter Earth Brewling sober after 5 s Brewed Up (~18 armor)",
        Fixed::from_ratio(17, 1)..=Fixed::from_ratio(19, 1),
    ));
}

#[test]
fn brewmaster_fire_brewling_cinder_dash_does_not_grant_brewed_up_without_scepter() {
    let (mut s, [brew, foe]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::DRUNKEN_BRAWLER, 4), (Ab::PRIMAL_SPLIT, 3)]),
        lina_at(500).item("item_heart").item("item_heart"),
    ]);
    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    let fire = s.summoned_by_template(brew, "npc_dota_brewmaster_fire_3", 0);
    s.unit(fire).at(arena_east(380)).hold();
    s.advance(100.ms());

    // Baseline: non-Scepter Fire Brewling is not Brewed Up.
    s.observe(fire).has_effect(Ef::BREWED_UP).assert_false();
    let base_as = s.unit_view(fire).attack_speed;

    // Without Aghanim's Scepter, Fire Brewling casting Cinder Dash must NOT grant Brewed Up.
    s.unit(fire).cast_on(Ab::CINDER_DASH, foe).until_cast();
    s.advance(200.ms());
    s.observe(fire).has_effect(Ef::BREWED_UP).assert_false();
    assert_eq!(
        s.unit_view(fire).attack_speed,
        base_as,
        "non-Scepter Fire Brewling must not gain Brewed Up attack speed from Cinder Dash"
    );

    // Scepter Fire Brewling starts Brewed Up for 5 s; casting Cinder Dash must NOT extend it.
    let (mut s2, [brew2, foe2]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::DRUNKEN_BRAWLER, 4), (Ab::PRIMAL_SPLIT, 3)])
            .item("item_ultimate_scepter"),
        lina_at(500).item("item_heart").item("item_heart"),
    ]);
    s2.hero(brew2).cast(Ab::PRIMAL_SPLIT).until_cast();
    let fire2 = s2.summoned_by_template(brew2, "npc_dota_brewmaster_fire_4", 0);
    s2.unit(fire2).at(arena_east(380)).hold();
    s2.advance(1.s());
    s2.observe(fire2).has_effect(Ef::BREWED_UP).assert_true();
    s2.unit(fire2).cast_on(Ab::CINDER_DASH, foe2).until_cast();
    s2.advance(4.5.s());
    s2.observe(fire2).has_effect(Ef::BREWED_UP).assert_false();
}

#[test]
fn brewmaster_primal_split_radiance_aura_transfers_when_earth_dies() {
    let (mut s, [brew, foe]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::PRIMAL_SPLIT, 3)])
            .item("item_radiance"),
        lina_at(300).item("item_heart").item("item_heart"),
    ]);
    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    let earth = s.summoned_by_template(brew, "npc_dota_brewmaster_earth_3", 0);
    let storm = s.summoned_by_template(brew, "npc_dota_brewmaster_storm_3", 0);
    let fire = s.summoned_by_template(brew, "npc_dota_brewmaster_fire_3", 0);
    s.unit(earth).at(arena_offset(250, -90)).hold();
    s.unit(storm).at(arena_offset(250, 90)).hold();
    // Move Fire outside 250u Permanent Immolation radius (open arena ground, 600u from foe).
    s.unit(fire).at(arena_offset(-300, 0)).hold();

    // Positive control: Radiance burns foe while Earth is alive.
    let m1 = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m1, foe)
        .by_item("item_radiance")
        .assert_in(Interval::data("Radiance burn while Earth lives", 30..=150));

    // Kill Earth -> Storm inherits Radiance aura and continues burning foe.
    for _ in 0..4 {
        s.unit(earth).damage(1000, Dk::Pure);
    }
    s.advance(600.ms());
    let m2 = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m2, foe)
        .by_item("item_radiance")
        .assert_in(Interval::data(
            "Radiance burn transferred to Storm after Earth dies",
            40..=200,
        ));
}

#[test]
fn brewmaster_liquid_courage_ignores_lane_creep_damage() {
    use dotaoss_proto::{CreepTier, UnitKind};

    let (mut s, [brew, foe]) = arena_passive([
        me().level(1)
            .item("item_heart")
            .item("item_heart")
            .item("item_heart"),
        lina_at(900),
    ]);
    // Spawn 4 Dire Super melee creeps (36..44 dmg in both engines) so both deal > 420 damage (> 400 Liquid Courage threshold).
    let creeps: Vec<_> = [
        arena_offset(110, -80),
        arena_offset(110, 80),
        arena_offset(-110, -80),
        arena_offset(-110, 80),
    ]
    .into_iter()
    .map(|at| s.spawn_demo_lane_creep(brew, Team::Dire, UnitKind::CreepMelee, CreepTier::Super, at))
    .collect();

    let m = s.checkpoint();
    for &c in &creeps {
        s.unit(c).attack(brew);
    }
    s.advance(7.0.s());
    for &c in &creeps {
        s.unit(c).hold();
    }
    // Positive control: creeps genuinely dealt > 420 damage (above 400 Liquid Courage threshold).
    s.observe_damage_since(m, brew).assert_in(Interval::data(
        "Super melee creeps deal > 420 dmg to Brewmaster",
        420..=950,
    ));

    // Lane creep damage does not trigger Liquid Courage (MS stays 310 in both engines).
    s.observe(brew).move_speed.assert_eq(Fixed::from_int(310));

    // Positive control: enemy hero damage >= 400 triggers Liquid Courage (+30% -> 403 MS).
    s.hero(foe).hit(brew, 500, Dk::Pure);
    s.advance(200.ms());
    s.observe(brew).move_speed.assert_eq(Fixed::from_int(403));
}

#[test]
fn brewmaster_liquid_courage_resets_7s_inactivity_timer_on_each_hit() {
    let (mut s, [brew, foe]) = arena_passive([me().level(20).item("item_heart"), lina_at(500)]);
    // Positive control: base MS is 310 before threshold is reached.
    s.observe(brew).move_speed.assert_eq(Fixed::from_int(310));

    // Three 160-damage hits spaced 4 s apart (< 7 s inactivity window):
    // cumulative 480 >= 400 threshold, while the last 7 s at t=8 s contain only 320 < 400.
    s.hero(foe).hit(brew, 160, Dk::Pure);
    s.advance(4.s());
    s.observe(brew).move_speed.assert_eq(Fixed::from_int(310));
    s.hero(foe).hit(brew, 160, Dk::Pure);
    s.advance(4.s());
    s.hero(foe).hit(brew, 160, Dk::Pure);
    s.advance(200.ms());
    s.observe(brew).move_speed.assert_eq(Fixed::from_int(403));
}

#[test]
fn brewmaster_liquid_courage_does_not_trigger_on_manta_illusion() {
    let (mut s, [brew, foe]) = arena_passive([me().level(20).item("item_manta"), lina_at(500)]);
    // Positive control: real Brewmaster triggers Liquid Courage (+30% + Manta +6% -> 421.6 MS) on 500 dmg.
    s.hero(foe).hit(brew, 500, Dk::Pure);
    s.advance(200.ms());
    s.observe(brew).move_speed.assert_in(Interval::data(
        "real Brewmaster triggers Liquid Courage (+30% with Manta +6% -> 421.6 MS)",
        Fixed::from_int(418)..=Fixed::from_int(425),
    ));

    // Pop Manta Style -> Manta illusion taking 500 damage must NOT trigger Liquid Courage
    // (stays at base+Manta 328.6 MS, not 421.6 MS).
    s.hero(brew).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu = s.illusion(brew, 0);
    s.unit(illu).hold();
    s.hero(foe).hit(illu, 500, Dk::Pure);
    s.advance(200.ms());
    s.observe(illu).move_speed.assert_in(Interval::data(
        "Manta illusion keeps base+Manta MS (328.6) without Liquid Courage",
        Fixed::from_int(325)..=Fixed::from_int(332),
    ));
}

#[test]
fn brewmaster_storm_dispel_magic_dispels_enemy_euls_cyclone() {
    let (mut s, [brew, foe]) = arena_passive([
        me().level(18).skills(&[(Ab::PRIMAL_SPLIT, 3)]),
        lina_at(350).item("item_cyclone"),
    ]);
    s.hero(brew).cast(Ab::PRIMAL_SPLIT).until_cast();
    let storm = s.summoned_by_template(brew, "npc_dota_brewmaster_storm_3", 0);
    let earth = s.summoned_by_template(brew, "npc_dota_brewmaster_earth_3", 0);
    let fire = s.summoned_by_template(brew, "npc_dota_brewmaster_fire_3", 0);
    s.unit(earth).at(arena_offset(-200, -180)).hold();
    s.unit(fire).at(arena_offset(-200, 180)).hold();
    s.unit(storm).at(arena_east(100)).hold();

    s.hero(foe).use_item_on("item_cyclone", foe).until_cast();
    s.advance(200.ms());
    // Positive control: foe is invulnerable in Eul's Cyclone.
    s.observe(foe).invulnerable.assert_true();

    s.unit(storm)
        .cast_on(Ab::DISPEL_MAGIC, arena_east(350))
        .until_cast();
    s.advance(200.ms());
    s.observe(foe).invulnerable.assert_false();
}

#[test]
fn brewmaster_shard_liquid_courage_active_triggers_brewed_up() {
    let (mut s, [brew, _]) = arena_passive([
        me().level(20).skills(&[(Ab::DRUNKEN_BRAWLER, 4)]).shard(),
        lina_at(900),
    ]);
    s.advance(200.ms());
    // Control: sober Earth stance armor at L20 (1 + 57/6 = 10.5 + 9 Earth = 19.5).
    s.observe(brew).armor.assert_in(Interval::data(
        "Sober Earth stance armor before Shard Liquid Courage (~19.5)",
        Fixed::from_ratio(19, 1)..=Fixed::from_ratio(20, 1),
    ));

    s.hero(brew).cast_on(Ab::LIQUID_COURAGE, brew).until_cast();
    s.advance(200.ms());
    // Brewed Up boosts Earth armor 2.5x: 10.5 + 22.5 = 33.0.
    s.observe(brew).armor.assert_in(Interval::data(
        "Brewed Up Earth stance armor after Shard Liquid Courage (~33.0)",
        Fixed::from_ratio(32, 1)..=Fixed::from_ratio(34, 1),
    ));
}

#[test]
#[ignore = "pv3 RED: Liquid Courage does not count the damage an ally deals to Brewmaster"]
fn liquid_courage_counts_the_purifying_flames_of_an_ally() {
    let (mut s, [brewmaster, _axe, oracle]) = TestServer::arena([
        Seat::rad(Hero::BREWMASTER).level(20).item("item_heart"),
        Seat::dire(Hero::AXE).east(900),
        Seat::rad(Hero::ORACLE)
            .offset(-300, 0)
            .level(20)
            .learn(Ab::PURIFYING_FLAMES, 4),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.observe(brewmaster)
        .move_speed
        .assert_eq(Fixed::from_int(310));
    for _ in 0..3 {
        s.hero(oracle)
            .refresh_hero(true, true)
            .cast_on(Ab::PURIFYING_FLAMES, brewmaster)
            .until_cast();
        s.advance(200.ms());
    }
    // Control: past the threshold of 400.
    s.observe_damage(brewmaster).assert_gt(400);
    s.advance(200.ms());
    // The quick second: 30 % more.
    s.observe(brewmaster)
        .move_speed
        .assert_eq(Fixed::from_int(403));
}

/// Storm of a level 3 Primal Split, and a Spirit Bear in its reach.
fn storm_and_bear() -> (TestServer, UnitHandle, UnitHandle) {
    let (mut s, [brewmaster, druid]) = TestServer::arena([
        Seat::rad(Hero::BREWMASTER)
            .level(18)
            .learn(Ab::PRIMAL_SPLIT, 3),
        Seat::dire(Hero::LONE_DRUID).east(1300).level(18),
    ])
    .passive()
    .build();
    s.hero(brewmaster).refresh_hero(true, true);
    s.hero(druid).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.hero(brewmaster).cast(Ab::PRIMAL_SPLIT).until_cast();
    let storm = s.summoned_by_template(brewmaster, "npc_dota_brewmaster_storm_3", 0);
    s.unit(storm).at(arena_east(0)).hold();
    s.unit(bear).at(arena_east(450)).hold();
    s.advance(300.ms());
    (s, storm, bear)
}

#[test]
#[ignore = "pv3 RED: Dispel Magic hurts a Spirit Bear as a summoned unit"]
fn dispel_magic_does_not_hurt_a_spirit_bear() {
    let (mut s, storm, bear) = storm_and_bear();
    let cast = s.checkpoint();
    s.unit(storm)
        .cast_on(Ab::DISPEL_MAGIC, arena_east(400))
        .until_cast();
    s.advance(200.ms());
    s.observe_damage_since(cast, bear)
        .by_ability(Ab::DISPEL_MAGIC)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Storm Cyclone lifts a Spirit Bear for as long as a creep"]
fn storm_cyclone_holds_a_spirit_bear_no_longer_than_a_hero() {
    let (mut s, storm, bear) = storm_and_bear();
    s.unit(storm).cast_on(Ab::STORM_CYCLONE, bear).until_cast();
    // 4.5 s at level 3 for a hero, 16 s for other units.
    s.advance(4.s());
    s.observe(bear).invulnerable.assert_true();
    s.advance(1.s());
    s.observe(bear).invulnerable.assert_false();
}

#[test]
#[ignore = "pv3 RED: no dispel takes Brewed Up off"]
fn brewed_up_is_taken_off_by_a_basic_dispel() {
    let (mut s, [brewmaster, _foe]) = TestServer::arena([
        Seat::rad(Hero::BREWMASTER)
            .level(18)
            .skills(&[(Ab::DRUNKEN_BRAWLER, 4), (Ab::THUNDER_CLAP, 4)]),
        Seat::dire(Hero::SVEN).east(200).level(20),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(brewmaster).cast(Ab::THUNDER_CLAP).until_cast();
    s.advance(500.ms());
    s.observe(brewmaster)
        .has_effect(Ef::BREWED_UP)
        .assert_true();
    s.hero(brewmaster).dispel(false, true);
    s.advance(100.ms());
    s.observe(brewmaster)
        .has_effect(Ef::BREWED_UP)
        .assert_false();
}
