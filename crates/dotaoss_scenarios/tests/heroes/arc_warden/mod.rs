//! Comprehensive Dota 7.42a (`build 7029`) black-box E2E tests for Arc Warden
//! (`npc_dota_hero_arc_warden`):
//! - Base Universal stats, level growth, L10L (+200 HP) & L20L (+7 all stats)
//! - Innate — Runic Infusion (+1.5 all stats per Power Rune, Water ignored, Tempest Double shares, Shard excluded)
//! - Q — Flux (ranks 1..4 mana/CD/range/DPS/slow, 225u company mute not widened by Gleipnir, L10R, L15R, Scepter silence/+2s/+50% DPS, dispel/Linken's/Lotus/BKB, dual Flux stacking, t=0 immediate tick & company-mute slow persistence)
//! - W — Magnetic Field (ranks 1..4 mana/CD/duration/AS, 100% outside evasion, inside hits, MKB True Strike, L15L, L25R, Gleipnir, rune pull)
//! - E — Spark Wraith (ranks 1..4 mana/CD/1.5s delay/dmg/100% slow, L20R, L25L, Gleipnir, Linken's bypass, Blink undisjointable, mid-flight BKB)
//! - R — Tempest Double (ranks 1..3 CD/duration, cloning abilities & items with independent CDs, age-based Tempest Penalty, Shard Haste/Arcane/Invis runes, bounty & spell handoff on death)

mod dotaoss_only;

use dotaoss_core::NeutralKind;
use dotaoss_core::{DOTA_ID, map_of};
use dotaoss_proto::DemoUnit;
use dotaoss_proto::Team;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, HeroId as Hero, RuneKind,
    StatusFlags as Sf, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::ab_key;
use dotaoss_testkit::UnitHandle;
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east,
    arena_offset, fixed,
};

fn me() -> Seat {
    Seat::rad(Hero::ARC_WARDEN)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

fn arena_passive<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

fn river_top_rune() -> Vec2 {
    map_of(DOTA_ID).rune_spots[0].at
}

// =============================================================================
// 1. Base Universal Stats, Level Growth, and Stat Talents (L10L, L20L)
// =============================================================================

#[test]
fn arc_warden_base_stats_level_growth_and_stat_talents() {
    let (mut s, [aw, _foe]) = arena_passive([me().level(1), lina_at(800).level(1)]);

    // L1 exact build 7029 Universal stats:
    // STR 20 (600 HP), AGI 22 (0 + 22/6 = 3.667 armor), INT 24 (75 + 12*24 = 363 mana), MS 300,
    // Universal dmg 23..29 + 0.45*(20+22+24=66) = 53..59.
    s.observe(aw).max_hp.assert_eq(600);
    s.observe(aw).max_mana.assert_eq(363);
    s.observe(aw).move_speed.assert_eq(fixed!(300));
    s.observe(aw).armor.assert_in(Interval::data(
        "L1 armor 0 + 22/6 = 3.667",
        Fixed::from_ratio(360, 100)..=Fixed::from_ratio(374, 100),
    ));
    s.observe(aw)
        .attack_damage
        .assert_in(Interval::data("L1 Universal attack damage 53..59", 52..=60));

    // L10 growth (+2.2 STR, +2.7 AGI, +2.6 INT per level):
    // STR 39.8 (floor 39 -> 980 HP), AGI 46.3 (7.717 armor), INT 47.4 (floor 47 -> 639 mana).
    s.hero(aw).level(10);
    s.observe(aw).max_hp.assert_eq(980);
    s.observe(aw).max_mana.assert_eq(639);
    s.observe(aw).armor.assert_in(Interval::data(
        "L10 armor 0 + 46.3/6 = 7.717",
        Fixed::from_ratio(765, 100)..=Fixed::from_ratio(779, 100),
    ));

    // L20: STR 61.8 (1420 HP), INT 73.4 (951 mana); L10L (+200 HP) + L20L (+7 all stats -> +140 HP, +84 mana).
    s.hero(aw).level(20);
    s.observe(aw).max_hp.assert_eq(1420);
    s.observe(aw).max_mana.assert_eq(951);
    s.hero(aw)
        .talent("special_bonus_hp_200")
        .talent("special_bonus_all_stats_7");
    s.advance(100.ms());
    s.observe(aw).max_hp.assert_eq(1760);
    s.observe(aw).max_mana.assert_eq(1035);
}

// =============================================================================
// 2. Q — Flux
// =============================================================================

#[test]
fn arc_warden_flux_rank_sweep_company_mute_scepter_talents_and_interactions() {
    let (mut s, [aw, foe, foe_ally]) = arena_passive([
        me().level(20),
        lina_at(500).level(1),
        lina_at(-350).level(1), // far west initially (foe is alone)
    ]);
    s.hero(foe)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");

    // R1..R4: mana 75 (from 951 -> 876), CD 16s, range 625/700/775/850,
    // MS slow 20/25/30/35% (232/217.5/203/188.5 on 290 MS Lina), 6s duration.
    // (Exact 13-tick t=0 start vs dotaoss 12-tick start is isolated in `arc_warden_flux_ticks_immediately_on_application`.)
    let ranks: [(i32, i32, i32, i32); 4] = [
        (600, 232, 64, 80),
        (680, 218, 128, 148),
        (750, 203, 190, 226),
        (820, 189, 256, 292),
    ];
    for (dx, slow_ms, dmg_lo, dmg_hi) in ranks {
        s.hero(aw).learn_ability_order(Ab::FLUX);
        s.hero(aw).refresh_hero(true, true);
        s.hero(foe).at(arena_east(dx)).set_pools(100, 100);

        let m = s.checkpoint();
        s.hero(aw)
            .cast_on(Ab::FLUX, foe)
            .until_effect(foe, Ef::FLUX_DEBUFF);
        s.observe(aw)
            .mana
            .assert_in(Interval::data("Flux 75 mana", 873..=881));
        s.observe(aw)
            .ability(Ab::FLUX)
            .cooldown
            .assert_in(Interval::data("Flux 16s CD", 15.0.s()..=16.0.s()));
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Flux alone MS slow",
            Fixed::from_int(slow_ms - 2)..=Fixed::from_int(slow_ms + 2),
        ));
        s.advance(2300.ms());
        s.observe(foe).has_effect(Ef::FLUX_DEBUFF).assert_true();
        s.wait_effect_end(foe, Ef::FLUX_DEBUFF);
        s.advance(100.ms());
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Flux full 6s magical damage",
            dmg_lo..=dmg_hi,
        ));
    }

    // Company within 225u mutes Flux DPS (and Gleipnir does NOT widen the 225u search radius!).
    s.hero(aw).item("item_gungir").refresh_hero(true, true);
    s.hero(foe).at(arena_east(500)).set_pools(100, 100);
    s.hero(foe_ally).at(arena_east(650)); // 150u from foe (<225u)
    let m_mute = s.checkpoint();
    s.hero(aw)
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    s.advance(1200.ms());
    s.observe_damage_since(m_mute, foe).assert_eq(0);
    // Move company to 260u (>225u, inside 300u if Gleipnir wrongly widened it!): Flux DPS resumes!
    s.hero(foe_ally).at(arena_east(760));
    let m_res = s.checkpoint();
    s.advance(1200.ms());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Flux active at 260u company (Gleipnir does NOT widen 225u)",
        Fixed::from_int(186)..=Fixed::from_int(191),
    ));
    s.observe_damage_since(m_res, foe)
        .assert_in(Interval::data("Flux ticks resume past 225u", 35..=95));
    s.wait_effect_end(foe, Ef::FLUX_DEBUFF);
    s.hero(foe_ally).at(arena_east(-350));

    // L10R (+200 cast range -> 1050), L15R (+20% slow -> 55% -> 130.5 MS),
    // Scepter (+2s duration -> 8s, +50% DPS -> 90/s, AND Silence while alone!).
    s.hero(aw)
        .talent("special_bonus_unique_arc_warden_5")
        .talent("special_bonus_unique_arc_warden_4")
        .item("item_ultimate_scepter")
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(1000)).set_pools(100, 100);
    let m_scep = s.checkpoint();
    s.hero(aw)
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    s.observe(foe).silenced.assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Flux L15R 55% slow (290 * 0.45 = 130.5)",
        Fixed::from_ratio(129, 1)..=Fixed::from_ratio(132, 1),
    ));
    s.advance(6800.ms());
    s.observe(foe).has_effect(Ef::FLUX_DEBUFF).assert_true();
    s.wait_effect_end(foe, Ef::FLUX_DEBUFF);
    s.advance(100.ms());
    s.observe_damage_since(m_scep, foe)
        .assert_in(Interval::data("Scepter Flux 8s @ 90 DPS", 510..=570));

    // Linken's blocks Flux; Lotus basic-dispels Flux (stopping remaining ticks!) AND reflects Flux onto Arc Warden.
    s.hero(foe).at(arena_east(500)).item("item_sphere");
    s.hero(aw).refresh_hero(true, true);
    s.hero(aw).cast_on(Ab::FLUX, foe).until_cast();
    s.advance(150.ms());
    s.observe(foe).has_effect(Ef::FLUX_DEBUFF).assert_false();

    s.hero(aw).refresh_hero(true, true);
    s.hero(aw)
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    s.activate_lotus(foe);
    s.observe(foe).has_effect(Ef::FLUX_DEBUFF).assert_false();
    let m_disp = s.checkpoint();
    s.advance(1200.ms());
    s.observe_damage_since(m_disp, foe).assert_eq(0);

    s.hero(aw).refresh_hero(true, true);
    s.hero(aw)
        .cast_on(Ab::FLUX, foe)
        .until_effect(aw, Ef::FLUX_DEBUFF);
    s.observe(aw).has_effect(Ef::FLUX_DEBUFF).assert_true();
    s.wait_effect_end(aw, Ef::FLUX_DEBUFF);
    s.wait_effect_end(foe, Ef::FLUX_DEBUFF);

    // BKB: Flux cast onto BKB target applies dormantly (slow & silence suppressed, reduced magical ticks through 60% BKB MR).
    s.hero(aw).refresh_hero(true, true);
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.wait_status(foe, Sf::DEBUFF_IMMUNE);
    let m_bkb = s.checkpoint();
    s.hero(aw).try_cast_on(Ab::FLUX, foe).allow_rejected();
    s.advance(1500.ms());
    s.observe(foe).move_speed.assert_eq(fixed!(290));
    s.observe(foe).silenced.assert_false();
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "Scepter Flux reduced magical ticks through BKB 60% MR",
        20..=45,
    ));
}

#[test]
fn arc_warden_flux_ticks_immediately_on_application() {
    let (mut s, [aw, foe]) = arena_passive([
        me().level(10).skills(&[(Ab::FLUX, 4)]),
        lina_at(500).level(1),
    ]);
    s.hero(foe).item("item_vitality_booster");

    let m = s.checkpoint();
    s.hero(aw)
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    // Control: slow applies immediately on application (290 * 0.65 = 188.5).
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Control: R4 Flux slows immediately to 188.5",
        Fixed::from_ratio(187, 1)..=Fixed::from_ratio(190, 1),
    ));
    // Live Dota 7029 deals the 1st Flux tick immediately at t=0 (total 13 ticks = 286 on L1 Lina).
    s.advance(150.ms());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "1st Flux tick fires immediately on application (~22)",
        18..=26,
    ));
    s.wait_effect_end(foe, Ef::FLUX_DEBUFF);
    s.advance(100.ms());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Full 6s R4 Flux deals 13 ticks (286) in Dota 7029",
        280..=292,
    ));
}

#[test]
fn arc_warden_flux_slow_persists_with_nearby_ally_while_dps_and_silence_mute() {
    let (mut s, [aw, foe, _foe_ally]) = arena_passive([
        me().level(10)
            .skills(&[(Ab::FLUX, 4)])
            .item("item_ultimate_scepter"),
        lina_at(500).level(1),
        lina_at(650).level(1), // 150u from foe (<225u)
    ]);

    let m_mute = s.checkpoint();
    s.hero(aw)
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    s.advance(1200.ms());
    // Control: nearby enemy ally (<225u) mutes both DPS (0) and Scepter Silence (false).
    s.observe_damage_since(m_mute, foe).assert_eq(0);
    s.observe(foe).silenced.assert_false();

    // In Dota 7029, Flux's 35% MS slow (188.5) STILL applies with nearby company.
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Flux slow persists at 188.5 even with company <225u in Dota 7029",
        Fixed::from_ratio(187, 1)..=Fixed::from_ratio(190, 1),
    ));
}

// =============================================================================
// 3. W — Magnetic Field (Ranks, Evasion, MKB, Talents, Gleipnir, Rune Pull)
// =============================================================================

#[test]
fn arc_warden_magnetic_field_rank_sweep_evasion_mkb_talents_and_gleipnir() {
    let (mut s, [aw, foe_out, foe_in]) = arena_passive([
        me().level(25),
        lina_at(500).level(1), // outside 300u Magnetic Field
        lina_at(200).level(1), // inside 300u Magnetic Field
    ]);

    // R1..R4: mana (60/70/80/90 from L25 1107 max), CD (20/19/18/17s), duration (4/5/6/7s).
    let ranks: [(i32, u64); 4] = [(60, 20), (70, 19), (80, 18), (90, 17)];
    for (mana_cost, cd_s) in ranks {
        s.hero(aw).learn_ability_order(Ab::MAGNETIC_FIELD);
        s.hero(aw).refresh_hero(true, true);
        s.hero(aw)
            .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
            .until_cast();
        s.observe(aw).mana.assert_in(Interval::data(
            "Magnetic Field mana cost",
            (1107 - mana_cost - 3)..=(1107 - mana_cost + 8),
        ));
        s.observe(aw)
            .ability(Ab::MAGNETIC_FIELD)
            .cooldown
            .assert_in(Interval::data(
                "Magnetic Field CD",
                ((cd_s - 1) * 1000).ms()..=(cd_s * 1000).ms(),
            ));
        s.advance(7500.ms());
    }

    // 100% evasion vs outside attacker; inside attacker hits; MKB True Strike pierces from outside!
    s.hero(aw).refresh_hero(true, true);
    s.hero(aw)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.advance(150.ms());
    let m_out = s.checkpoint();
    s.hero(foe_out).attack(aw);
    s.advance(2500.ms());
    s.hero(foe_out).stop();
    s.advance(200.ms());
    s.observe_damage_since(m_out, aw).assert_eq(0);

    let m_in = s.checkpoint();
    s.hero(foe_in).attack(aw).until_hit_on(aw);
    s.hero(foe_in).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_in, aw).assert_in(Interval::data(
        "Attacker inside Magnetic Field lands hit",
        20..=45,
    ));

    s.hero(foe_out).item("item_monkey_king_bar");
    let m_mkb = s.checkpoint();
    s.hero(foe_out).attack(aw).until_hit_on(aw);
    s.hero(foe_out).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_mkb, aw).assert_in(Interval::data(
        "MKB True Strike pierces Magnetic Field from outside",
        40..=150,
    ));
    s.advance(5000.ms()); // wait out remaining R4 7s field

    // L15L (+25 AS), L25R (-4s CD -> 13s), and Gleipnir (+75 radius -> 375u shields aw at east(340) from ARENA_WEST!).
    s.hero(aw)
        .talent("special_bonus_unique_arc_warden_3")
        .talent("special_bonus_unique_arc_warden_9")
        .item("item_gungir")
        .refresh_hero(true, true)
        .at(arena_east(340));
    s.hero(foe_in)
        .at(arena_east(800))
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .set_pools(100, 100); // outside 375u field, 460u from aw (<625u range)
    s.hero(aw)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.observe(aw)
        .ability(Ab::MAGNETIC_FIELD)
        .cooldown
        .assert_in(Interval::data(
            "L25R Magnetic Field 13s CD",
            12.0.s()..=13.0.s(),
        ));
    s.advance(150.ms());
    let m_gleip = s.checkpoint();
    s.hero(foe_in).attack(aw);
    s.advance(2200.ms());
    s.hero(foe_in).stop();
    s.advance(200.ms());
    s.observe_damage_since(m_gleip, aw).assert_eq(0);

    // Attack speed inside R4+L15L Magnetic Field (+135 AS -> ~322 AS -> ~5 hits / ~550 dmg in 2.6s)
    // vs outside after field expires (~187 AS -> ~3 hits / ~330 dmg in 2.6s).
    let m_as_in = s.checkpoint();
    s.hero(aw).attack(foe_in);
    s.advance(2600.ms());
    s.hero(aw).stop();
    s.advance(400.ms());
    s.observe_damage_since(m_as_in, foe_in)
        .assert_in(Interval::data(
            "Inside R4+L15L Magnetic Field (+135 AS -> 5 hits in 2.6s)",
            470..=660,
        ));
    s.advance(3000.ms()); // wait out remaining R4 7s field
    s.hero(foe_in).set_pools(100, 100);
    let m_as_out = s.checkpoint();
    s.hero(aw).attack(foe_in);
    s.advance(2600.ms());
    s.hero(aw).stop();
    s.advance(400.ms());
    s.observe_damage_since(m_as_out, foe_in)
        .assert_in(Interval::data(
            "Outside expired Magnetic Field (base ~187 AS -> 3 hits in 2.6s)",
            270..=400,
        ));
}

#[test]
fn arc_warden_magnetic_field_pulls_and_activates_power_rune() {
    let rune_pos = river_top_rune();
    let aw_pos = rune_pos + Vec2::from_ints(-280, 280); // ~396u NW (outside 300u field, inside 2000u pull!)
    let (mut s, [aw, _foe]) = TestServer::arena([
        Seat::rad(Hero::ARC_WARDEN)
            .level(10)
            .skills(&[(Ab::MAGNETIC_FIELD, 4)])
            .at(aw_pos),
        Seat::dire(Hero::LINA).at(ARENA_EAST),
    ])
    .passive()
    .build();

    let rune = s.spawn_rune_at(aw, RuneKind::Haste, rune_pos);
    s.advance(100.ms());
    s.hero(aw).cast_on(Ab::MAGNETIC_FIELD, aw_pos).until_cast();
    s.wait_rune_gone(aw, rune, 6.s());
    s.observe(aw).has_effect(Ef::RUNE_HASTE).assert_true();
    s.observe(aw).move_speed.assert_eq(fixed!(550));
}

// =============================================================================
// 4. E — Spark Wraith (Ranks, Delay, Talents, Gleipnir, Linken's, Blink, BKB)
// =============================================================================

#[test]
fn arc_warden_spark_wraith_rank_sweep_talents_gleipnir_linkens_and_undisjointable() {
    let (mut s, [aw, foe]) = arena_passive([me().level(25), lina_at(450).level(1)]);
    s.hero(foe)
        .item("item_vitality_booster")
        .item("item_vitality_booster");

    // R1..R4: mana 80 (from 1107 -> 1027), CD 4s, 1.5s activation delay (0 dmg before 1.5s!),
    // magical dmg 100/170/240/310 (72/122/172/222 on L1 Lina), 100% MS slow (100 MS) for 0.7/0.8/0.9/1.0s.
    let ranks: [i32; 4] = [72, 122, 172, 222];
    for want_dmg in ranks {
        s.hero(aw).learn_ability_order(Ab::SPARK_WRAITH);
        s.hero(aw).refresh_hero(true, true);
        s.hero(foe).at(arena_east(450)).set_pools(100, 100);

        let m = s.checkpoint();
        s.hero(aw)
            .cast_on(Ab::SPARK_WRAITH, arena_east(450))
            .until_cast();
        s.observe(aw)
            .mana
            .assert_in(Interval::data("Spark Wraith 80 mana", 1024..=1033));
        s.observe(aw)
            .ability(Ab::SPARK_WRAITH)
            .cooldown
            .assert_in(Interval::data("Spark Wraith 4s CD", 3.3.s()..=4.0.s()));
        s.advance(1000.ms());
        s.observe_damage_since(m, foe).assert_eq(0);
        s.wait_effect(foe, Ef::SPARK_WRAITH_SLOW);
        s.observe(foe).move_speed.assert_eq(fixed!(100));
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Spark Wraith magical damage",
            (want_dmg - 4)..=(want_dmg + 4),
        ));
        s.wait_effect_end(foe, Ef::SPARK_WRAITH_SLOW);
        s.observe(foe).move_speed.assert_eq(fixed!(290));
    }

    // L25L (+240 dmg -> 550; on Lina with Linken's +15 INT = 30.375% MR -> 383),
    // Linken's Sphere does NOT block, Blink Dagger does NOT disjoint!
    s.hero(aw)
        .talent("special_bonus_unique_arc_warden")
        .refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(450))
        .item("item_sphere")
        .item("item_blink")
        .set_pools(100, 100);
    let m_blink = s.checkpoint();
    s.hero(aw)
        .cast_on(Ab::SPARK_WRAITH, arena_east(250))
        .until_cast();
    s.advance(1500.ms());
    s.hero(foe)
        .use_item_on("item_blink", arena_offset(450, 500))
        .until_cast();
    s.wait_effect(foe, Ef::SPARK_WRAITH_SLOW);
    s.observe_damage_since(m_blink, foe)
        .assert_in(Interval::data(
            "L25L Spark Wraith 550 dmg ignores Linken's & Blink disjoint (~383)",
            376..=392,
        ));
    s.wait_effect_end(foe, Ef::SPARK_WRAITH_SLOW);

    // Gleipnir widens search radius 375u -> 450u (foe at 420u missed without Gleipnir, hit with Gleipnir).
    s.hero(aw).refresh_hero(true, true);
    s.hero(foe).at(arena_east(720)).set_pools(100, 100);
    let m_no_g = s.checkpoint();
    s.hero(aw)
        .cast_on(Ab::SPARK_WRAITH, arena_east(300))
        .until_cast();
    s.advance(2200.ms());
    s.observe_damage_since(m_no_g, foe).assert_eq(0);

    s.hero(aw).item("item_gungir").refresh_hero(true, true);
    let m_g = s.checkpoint();
    s.hero(aw)
        .cast_on(Ab::SPARK_WRAITH, arena_east(300))
        .until_cast();
    s.wait_effect(foe, Ef::SPARK_WRAITH_SLOW);
    s.observe_damage_since(m_g, foe).assert_in(Interval::data(
        "Gleipnir 450u Spark Wraith hits at 420u (~383)",
        376..=392,
    ));
    s.wait_effect_end(foe, Ef::SPARK_WRAITH_SLOW);

    // L20R (+30s Spark Wraith duration -> stays armed past base 16s, triggering at 18s!).
    s.hero(aw)
        .talent("special_bonus_unique_arc_warden_7")
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(1200)).set_pools(100, 100);
    s.hero(aw)
        .cast_on(Ab::SPARK_WRAITH, arena_east(300))
        .until_cast();
    s.advance(18.s());
    let m_dur = s.checkpoint();
    s.hero(foe).at(arena_east(300));
    s.wait_effect(foe, Ef::SPARK_WRAITH_SLOW);
    s.observe_damage_since(m_dur, foe).assert_in(Interval::data(
        "L20R +30s Spark Wraith still armed at 18s (~383)",
        376..=392,
    ));
}

#[test]
fn arc_warden_spark_wraith_midflight_bkb_and_active_bkb() {
    let (mut s, [aw, foe]) = arena_passive([
        me().level(10).skills(&[(Ab::SPARK_WRAITH, 4)]),
        lina_at(550).level(1),
    ]);
    s.hero(foe).item("item_vitality_booster");

    let m_ctrl = s.checkpoint();
    s.hero(aw)
        .cast_on(Ab::SPARK_WRAITH, arena_east(250))
        .until_cast();
    s.wait_effect(foe, Ef::SPARK_WRAITH_SLOW);
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control: Spark Wraith R4 vs un-BKB Lina (~222)",
            216..=228,
        ));
    s.wait_effect_end(foe, Ef::SPARK_WRAITH_SLOW);

    // Pop BKB mid-flight: deals 310 * 0.715 * 0.40 = ~89 magical dmg (60% BKB MR) while blocking slow (MS 290).
    s.hero(aw).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(aw)
        .cast_on(Ab::SPARK_WRAITH, arena_east(250))
        .until_cast();
    s.advance(1650.ms());
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.wait_status(foe, Sf::DEBUFF_IMMUNE);
    let m_bkb = s.checkpoint();
    s.advance(800.ms());
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "Mid-flight Spark Wraith through BKB 60% MR (~89)",
        84..=94,
    ));
    s.observe(foe).move_speed.assert_eq(fixed!(290));
}

// =============================================================================
// 5. Innate — Runic Infusion (via Magnetic Field rune activation — 100% VScript-clean!)
// =============================================================================

#[test]
fn arc_warden_runic_infusion_power_runes_water_ignored_double_shares_and_shard_excluded() {
    let rune_pos = river_top_rune();
    let aw_pos = rune_pos + Vec2::from_ints(-120, 120);
    let aw_shard_pos = rune_pos + Vec2::from_ints(-320, 320);
    let (mut s, [aw, aw_shard, _foe]) = TestServer::arena([
        Seat::rad(Hero::ARC_WARDEN)
            .level(6)
            .skills(&[(Ab::MAGNETIC_FIELD, 1), (Ab::TEMPEST_DOUBLE, 1)])
            .at(aw_pos),
        Seat::rad(Hero::ARC_WARDEN)
            .level(6)
            .skills(&[(Ab::TEMPEST_DOUBLE, 1)])
            .at(aw_shard_pos),
        Seat::dire(Hero::LINA).at(ARENA_EAST),
    ])
    .passive()
    .build();

    // L6 Arc Warden: STR 31.0 (820 HP), INT 37.0 (519 mana).
    s.observe(aw).max_hp.assert_eq(820);
    s.observe(aw).max_mana.assert_eq(519);

    // 1st Power Rune (Haste) activated via Magnetic Field: +1.5 all stats -> STR 32.5 (840 HP), INT 38.5 (531 mana).
    let r1 = s.spawn_rune_at(aw, RuneKind::Haste, rune_pos);
    s.advance(100.ms());
    s.hero(aw)
        .cast_on(Ab::MAGNETIC_FIELD, rune_pos)
        .until_cast();
    s.wait_rune_gone(aw, r1, 3.s());
    s.observe(aw).max_hp.assert_eq(840);
    s.observe(aw).max_mana.assert_eq(531);

    // 2nd Power Rune (Arcane): +3.0 total -> STR 34.0 (880 HP), INT 40.0 (555 mana).
    s.advance(4500.ms());
    s.hero(aw).refresh_hero(true, true);
    let r2 = s.spawn_rune_at(aw, RuneKind::Arcane, rune_pos);
    s.advance(100.ms());
    s.hero(aw)
        .cast_on(Ab::MAGNETIC_FIELD, rune_pos)
        .until_cast();
    s.wait_rune_gone(aw, r2, 3.s());
    s.observe(aw).max_hp.assert_eq(880);
    s.observe(aw).max_mana.assert_eq(555);

    // Water Rune grants 0 stacks (HP & mana unchanged).
    s.advance(4500.ms());
    s.hero(aw).refresh_hero(true, true);
    let r_w = s.spawn_rune_at(aw, RuneKind::Water, rune_pos);
    s.advance(100.ms());
    s.hero(aw)
        .cast_on(Ab::MAGNETIC_FIELD, rune_pos)
        .until_cast();
    s.wait_rune_gone(aw, r_w, 3.s());
    s.observe(aw).max_hp.assert_eq(880);
    s.observe(aw).max_mana.assert_eq(555);

    // Wait out Main's Magnetic Field (4s), then Tempest Double activates a Power Rune -> shares +1.5 all stats with Main!
    // Total +4.5 -> STR 35.5 (900 HP), INT 41.5 (567 mana).
    s.advance(4500.ms());
    let dbl_pos = rune_pos + Vec2::from_ints(120, -120);
    s.hero(aw).cast_on(Ab::TEMPEST_DOUBLE, dbl_pos).until_cast();
    let double = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.unit(double).hold();
    let r3 = s.spawn_rune_at(aw, RuneKind::AmplifyDamage, rune_pos);
    s.advance(100.ms());
    s.unit(double)
        .cast_on(Ab::MAGNETIC_FIELD, rune_pos)
        .until_cast();
    s.wait_rune_gone(aw, r3, 3.s());
    s.observe(aw).max_hp.assert_eq(900);
    s.observe(aw).max_mana.assert_eq(567);

    // Shard runes granted on freshly summoned Tempest Double do NOT add Runic Infusion stacks!
    s.hero(aw_shard).shard();
    s.observe(aw_shard).max_hp.assert_eq(820);
    s.hero(aw_shard)
        .cast_on(
            Ab::TEMPEST_DOUBLE,
            aw_shard_pos + Vec2::from_ints(-120, 120),
        )
        .until_cast();
    let d_shard = s.summoned(aw_shard, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.unit(d_shard).hold();
    s.observe(d_shard).has_effect(Ef::RUNE_HASTE).assert_true();
    s.observe(d_shard).has_effect(Ef::RUNE_ARCANE).assert_true();
    s.observe(d_shard)
        .has_effect(Ef::RUNE_INVISIBILITY)
        .assert_true();
    s.observe(d_shard).move_speed.assert_eq(fixed!(550));
    s.observe(aw_shard).max_hp.assert_eq(820);
}

// =============================================================================
// 6. R — Tempest Double (Cloning, Independent CDs, Dual Flux, Penalty, Bounty, Handoff)
// =============================================================================

#[test]
fn arc_warden_tempest_double_cloning_dual_flux_penalty_bounty_and_handoff() {
    let (mut s, [aw, foe]) = arena_passive([
        me().level(12)
            .skills(&[
                (Ab::FLUX, 4),
                (Ab::MAGNETIC_FIELD, 4),
                (Ab::SPARK_WRAITH, 4),
                (Ab::TEMPEST_DOUBLE, 2),
            ])
            .item("item_dagon"),
        lina_at(500).level(1),
    ]);
    s.hero(foe)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");

    // Put Main's Magnetic Field & Dagon on cooldown -> Double spawns with fresh 0 CDs!
    s.hero(aw)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.hero(aw).use_item_on("item_dagon", foe).until_cast();
    s.hero(foe).set_pools(100, 100);

    // R2 Tempest Double: 0 mana, 55s CD, 21s duration.
    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    s.observe(aw)
        .ability(Ab::TEMPEST_DOUBLE)
        .cooldown
        .assert_in(Interval::data(
            "R2 Tempest Double 55s CD",
            53.5.s()..=55.0.s(),
        ));
    let double = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.unit(double).hold();

    // Double can independently cast Dagon (400 * 0.715 = 286 on L1 Lina) while Main's Dagon is on CD!
    let m_dag = s.checkpoint();
    s.unit(double).use_item_on("item_dagon", foe).until_cast();
    s.unit(double).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_dag, foe).assert_in(Interval::data(
        "Double Dagon 400 magic on L1 Lina (~286)",
        280..=292,
    ));

    // Move foe to east(780) (>625u from Double at east(50) while holding so Double cannot auto-attack!) and test Dual Flux!
    // Main + Double both cast R4 Flux (850u range) -> -70% stacked slow (100 MS floor) & 2x DPS (~190..280 over 2.4s)!
    s.unit(double).at(arena_east(50)).hold();
    s.hero(foe).at(arena_east(780)).set_pools(100, 100);
    let m_df = s.checkpoint();
    s.hero(aw).cast_on(Ab::FLUX, foe).until_cast();
    s.unit(double).cast_on(Ab::FLUX, foe).until_cast();
    s.unit(double).hold();
    s.advance(400.ms());
    s.observe(foe).move_speed.assert_eq(fixed!(100));
    s.advance(1700.ms());
    // Flux alone: the shot Double had already begun at 450u still lands after both are moved.
    s.observe_damage_since(m_df, foe)
        .by_ability(Ab::FLUX)
        .assert_in(Interval::data(
            "Dual Flux (Main+Double) 2.4s stacked dmg",
            180..=290,
        ));
    s.wait_effect_end(foe, Ef::FLUX_DEBUFF);

    // Tempest Penalty: age-based linear MS slow (up to 35% over 21s lifetime):
    // after ~11s total age (~52% of 21s), Double MS drops from 300 to ~235..260!
    s.advance(4500.ms());
    s.observe(double).move_speed.assert_in(Interval::data(
        "Tempest Penalty age-based slow near mid-life (<265 MS)",
        Fixed::from_int(215)..=Fixed::from_int(265),
    ));

    // Handoff + Bounty: Double casts Spark Wraith, then Double dies -> Main stays alive,
    // AND the handed-off Spark Wraith STILL arms & damages foe for ~222 magical!
    s.hero(foe).set_pools(100, 100);
    let m_ho = s.checkpoint();
    s.unit(double)
        .cast_on(Ab::SPARK_WRAITH, arena_east(780))
        .until_cast();
    s.unit(double).set_pools(1, 100);
    s.unit(double).damage(1000, Dk::Pure);
    s.advance(200.ms());
    s.observe(double).alive.assert_false();
    s.observe(aw).alive.assert_true();
    s.wait_effect(foe, Ef::SPARK_WRAITH_SLOW);
    s.observe_damage_since(m_ho, foe).assert_in(Interval::data(
        "Handed-off Spark Wraith deals ~222 after Double dies",
        216..=228,
    ));
}

// =============================================================================
// 7. Meta-review probes: Tempest Double bounty and penalty timeline
// =============================================================================

/// Tempest Double death pays `bounty_xp = 100 + 10 * hero level` to its killer: 220 XP for a L12
/// Arc Warden, and the main hero lives on. (Live Dota reads 221: the oracle's post-horn game adds
/// its 1 XP / 1.2s passive trickle, which the arena does not run.)
#[test]
fn arc_warden_tempest_double_kill_pays_level_scaled_xp_bounty() {
    let (mut s, [aw, foe]) = arena_passive([
        me().level(12).skills(&[(Ab::TEMPEST_DOUBLE, 2)]),
        lina_at(400).level(1),
    ]);
    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(200))
        .until_cast();
    let double = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.unit(double).hold();
    s.unit(double).set_pools(1, 100);
    s.advance(100.ms());
    s.observe(foe).xp.assert_eq(0);
    s.hero(foe).attack(double).until_death_of(double);
    s.hero(foe).stop();
    s.advance(100.ms());
    s.observe(aw).alive.assert_true();
    s.observe(foe).xp.assert_eq(220);
}

/// Tempest Penalty timeline: the double's move speed falls linearly with age to `max_slow = 35%`
/// over the R2 21s lifetime (300 MS -> 195 MS). Each read allows a 3-frame age window
/// (`35% / 21s` of 300 MS is 1/6 MS per 30 Hz frame) for the frames between the double's spawn
/// and the read; both engines read 2 frames of age (Dota 299.667, `dotaoss` 299.67 as it keeps
/// whole basis points of slow).
#[test]
fn arc_warden_tempest_double_penalty_slow_grows_linearly_with_age() {
    let (mut s, [aw, _foe]) = arena_passive([
        me().level(12).skills(&[(Ab::TEMPEST_DOUBLE, 2)]),
        lina_at(1500).level(1),
    ]);
    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(200))
        .until_cast();
    let double = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.unit(double).hold();
    // 300 * (1 - 0.35 * age / 21s) = 300 * (63000 - 35 * frames) / 63000 at age = elapsed + 0..=3 frames.
    let at_age = |elapsed_frames: i32| {
        let ms = |frames: i32| Fixed::from_ratio(300 * (63_000 - 35 * frames), 63_000);
        Interval::data(
            "Tempest Penalty 35% over 21s, age elapsed + 0..=3 frames",
            ms(elapsed_frames + 3)..=ms(elapsed_frames),
        )
    };
    s.observe(double).move_speed.assert_in(at_age(0));
    s.advance(7.s());
    s.observe(double).move_speed.assert_in(at_age(210));
    s.advance(7.s());
    s.observe(double).move_speed.assert_in(at_age(420));
    s.advance(6.5.s());
    s.observe(double).move_speed.assert_in(at_age(615));
}

/// BKB's duration falls with each use by the same hero (9 -> 8s). The Tempest Double's own BKB
/// continues the main hero's count: after the main's first BKB, the double's lasts 8s.
#[test]
fn arc_warden_tempest_double_bkb_continues_main_hero_duration_tier() {
    let (mut s, [aw, _foe]) = arena_passive([
        me().level(12)
            .skills(&[(Ab::TEMPEST_DOUBLE, 2)])
            .item("item_black_king_bar"),
        lina_at(1500).level(1),
    ]);
    s.hero(aw).use_item("item_black_king_bar").until_cast();
    s.wait_status(aw, Sf::DEBUFF_IMMUNE);
    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(200))
        .until_cast();
    let double = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.unit(double).hold();
    s.unit(double).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(double).debuff_immune.assert_true();
    s.advance(7.6.s());
    s.observe(double).debuff_immune.assert_true();
    s.advance(0.6.s());
    s.observe(double).debuff_immune.assert_false();
}

/// Flux company: an allied lane creep of the target standing within 225u counts as company and
/// mutes the damage (the target is not "alone").
#[test]
fn arc_warden_flux_allied_creep_of_target_mutes_damage() {
    let (mut s, [aw, foe]) = arena_passive([
        me().level(10).skills(&[(Ab::FLUX, 4)]),
        lina_at(500).level(1),
    ]);
    let creep = s.spawn_demo_melee_creep(foe, dotaoss_proto::Team::Dire, arena_east(650));
    s.advance(100.ms());
    s.unit(creep).hold();
    let mark = s.checkpoint();
    s.hero(aw)
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    s.advance(1.2.s());
    s.observe_damage_since(mark, foe).assert_eq(0);
}

#[test]
fn skills_tempest_double_uses_its_own_copied_black_king_bar() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    let double = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.observe(double)
        .item("item_black_king_bar")
        .has
        .assert_true();
    s.unit(double).use_item("item_black_king_bar").until_cast();
    s.advance(166.ms());
    s.observe(double).debuff_immune.assert_true();
    s.observe(arc).debuff_immune.assert_false();
}

#[test]
fn skills_extra_tempest_double_copies_boots_but_not_bottle() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .item("item_boots")
            .item("item_bottle")
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    let double = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.observe(double).item("item_boots").has.assert_true();
    s.observe(double).item("item_bottle").has.assert_false();
}

#[test]
fn skills_extra_tempest_double_shard_grants_invisibility_and_haste() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .shard()
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    let double = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    // Invisibility Rune has a data-defined two-second fade.
    s.advance(3.s());
    s.observe(double).invisible.assert_true();
    s.observe(arc).invisible.assert_false();
    s.observe(double).move_speed.assert_eq(fixed!(550));
}

#[test]
fn skills_edges_tempest_double_survives_the_originals_death() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    let double = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.hero(arc).suicide();
    s.advance(166.ms());
    s.observe(arc).alive.assert_false();
    s.observe(double).alive.assert_true();
}

/// Each Flux on a unit runs on its own, those of one Arc Warden too: live (build 7029) keeps two
/// `modifier_arc_warden_flux` side by side, each with its own ticks and its own slow.
#[test]
fn arc_warden_second_flux_of_his_own_runs_beside_the_first() {
    // Flux R4: 60 damage a second, a tick of 30 at once and every half second for 6 s: 22 on Lina.
    let (mut s, [aw, foe]) = arena_passive([
        me().level(7).skills(&[(Ab::FLUX, 4)]),
        lina_at(400).items(["item_heart", "item_heart"]),
    ]);
    // Control: one Flux ticks at 0, 0.5 and 1 s, in both engines.
    let first = s.checkpoint();
    s.hero(aw)
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    s.advance(1.2.s());
    s.observe_damage_since(first, foe)
        .by_ability(Ab::FLUX)
        .assert_eq(3 * 22);

    // Three seconds of both: six ticks of each. Live 264, dotaoss 132.
    s.hero(aw).refresh_hero(true, true);
    s.hero(aw).cast_on(Ab::FLUX, foe).until_cast();
    let both = s.checkpoint();
    s.advance(3.s());
    s.observe_damage_since(both, foe)
        .by_ability(Ab::FLUX)
        .assert_eq(12 * 22);
}

/// Live Dota 7.42a (`build 7029`): R3 Flux (45 DPS = 22.5 raw / 0.5s beat) deals 221 total
/// magical damage over its 13 beats on L1 Lina (26.5% MR -> 16.54 -> 17/beat x 13 = 221).
/// Integer truncation of 22.5 to 22 raw before MR loses 7 damage (214).
#[test]
fn arc_warden_flux_r3_does_not_truncate_half_damage_per_beat() {
    let (mut s, [aw, foe]) = arena_passive([
        me().level(7).skills(&[(Ab::FLUX, 2)]),
        lina_at(450).items(["item_vitality_booster"; 3]),
    ]);

    // Control: R2 Flux (30 DPS = exact 15 raw / beat) deals 143 in both engines.
    let m2 = s.checkpoint();
    s.hero(aw)
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    s.wait_effect_end(foe, Ef::FLUX_DEBUFF);
    s.advance(100.ms());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::FLUX)
        .assert_in(Interval::data("R2 Flux 13 beats = 143", 142..=144));

    // Probe: R3 Flux (45 DPS = 22.5 raw / beat) deals 221 live vs 214 in dotaoss.
    s.hero(aw).learn(Ab::FLUX, 1).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    let m3 = s.checkpoint();
    s.hero(aw)
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    s.wait_effect_end(foe, Ef::FLUX_DEBUFF);
    s.advance(100.ms());
    s.observe_damage_since(m3, foe)
        .by_ability(Ab::FLUX)
        .assert_in(Interval::data("R3 Flux 13 beats = 221 live", 220..=222));
}

/// Live Dota 7.42a (`build 7029`): Tempest Double retains its own ability cooldowns across
/// resummons — if Double #1 casts Flux (16s CD), dies, and Main summons Double #2 a second later,
/// Double #2 spawns with Flux still on ~14s cooldown while Main's Flux stays at 0s.
#[test]
fn arc_warden_tempest_double_keeps_ability_cooldowns_across_summons() {
    let (mut s, [aw, foe]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::FLUX, 4), (Ab::TEMPEST_DOUBLE, 3)]),
        lina_at(450).items(["item_heart", "item_heart"]),
    ]);

    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(120))
        .until_cast();
    let td1 = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.unit(td1).cast_on(Ab::FLUX, foe).until_cast();
    // Control: Main's Flux remains at 0s CD; TD1's Flux is on ~16s CD.
    s.observe(aw).ability(Ab::FLUX).cooldown.assert_eq(0.s());
    s.observe(td1)
        .ability(Ab::FLUX)
        .cooldown
        .assert_in(Interval::data("TD1 Flux on ~16s CD", 15.0.s()..=16.1.s()));

    // Kill TD1, refresh Main, summon TD2 after ~0.5s: TD2 keeps TD1's remaining Flux CD.
    s.hero(foe)
        .hit(td1, 10_000, dotaoss_proto::DamageKind::Pure);
    s.advance(400.ms());
    s.hero(aw).refresh_hero(true, true);
    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(120))
        .until_cast();
    let td2 = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.observe(aw).ability(Ab::FLUX).cooldown.assert_eq(0.s());
    s.observe(td2)
        .ability(Ab::FLUX)
        .cooldown
        .assert_in(Interval::data(
            "TD2 retains TD1 Flux CD (~14..16s)",
            13.5.s()..=16.0.s(),
        ));
}

/// Live Dota 7.42a (`build 7029`): a Tempest Double summoned by an Arc Warden who consumed
/// Aghanim's Blessing (`item_ultimate_scepter_roshan`) inherits the consumed Scepter upgrade, so
/// the Double's Flux silences an isolated enemy.
#[test]
fn arc_warden_tempest_double_inherits_consumed_scepter_blessing() {
    let (mut s, [aw, foe1, foe2]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::FLUX, 4), (Ab::TEMPEST_DOUBLE, 3)])
            .item("item_ultimate_scepter_roshan"),
        lina_at(500).item("item_heart"),
        Seat::dire(Hero::LINA).east(-500).item("item_heart"),
    ]);

    s.hero(aw)
        .use_item("item_ultimate_scepter_roshan")
        .until_cast();
    s.observe(aw)
        .item("item_ultimate_scepter_roshan")
        .has
        .assert_false();

    // Control: Main's Flux silences foe1 via consumed Scepter Blessing.
    s.hero(aw)
        .cast_on(Ab::FLUX, foe1)
        .until_effect(foe1, Ef::FLUX_DEBUFF);
    s.observe(foe1).silenced.assert_true();

    // Probe: Tempest Double inherits consumed Scepter Blessing and its Flux silences foe2.
    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(-150))
        .until_cast();
    let td = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.unit(td)
        .cast_on(Ab::FLUX, foe2)
        .until_effect(foe2, Ef::FLUX_DEBUFF);
    s.observe(foe2).silenced.assert_true();
}

/// Live Dota 7.42a (`build 7029`): a Tempest Double summoned by an Arc Warden who consumed a Moon
/// Shard inherits `modifier_item_moon_shard_consumed` (+60 attack speed), landing more attacks in
/// the same window than a Double without consumed Moon Shard.
#[test]
fn arc_warden_tempest_double_inherits_consumed_moon_shard_attack_speed() {
    let (mut s, [aw, foe]) = arena_passive([
        me().level(6).skills(&[(Ab::TEMPEST_DOUBLE, 1)]).items([
            "item_bloodthorn",
            "item_relic",
            "item_relic",
        ]),
        Seat::dire(Hero::LINA)
            .level(30)
            .east(350)
            .items(["item_heart"; 3]),
    ]);

    // Control: Tempest Double BEFORE Main consumes Moon Shard (L6 AW + Bloodthorn -> ~0.92s/hit;
    // at 150u flight 0.167s -> 4th launch at ~2.58s, 5th at ~3.50s -> 4 hits in 2.9s, ~108.5/hit).
    // Main casts Soul Rend on foe first so Tempest Penalty blind cannot cause random misses and
    // the newly summoned Double does not auto-acquire before its explicit attack order.
    s.hero(aw).use_item_on("item_bloodthorn", foe).until_cast();
    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(200))
        .until_cast();
    let td_bare = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    let m_bare = s.checkpoint();
    s.unit(td_bare).attack(foe).until_hit_on(foe);
    s.advance(2.9.s());
    s.unit(td_bare).stop();
    s.advance(300.ms());
    s.observe_damage_since(m_bare, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Bare Double 4 hits in 2.9s (~434 dmg)",
            420..=455,
        ));

    // Probe: Main consumes Moon Shard (+60 AS -> ~0.69s/hit -> 5th launch at ~2.60s,
    // 6th at ~3.30s -> 5 hits in 2.9s, ~542 dmg).
    s.hero(foe)
        .hit(td_bare, 10_000, dotaoss_proto::DamageKind::Pure);
    s.hero(aw).item("item_moon_shard").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(aw).use_item_on("item_moon_shard", aw).until_cast();
    s.observe(aw).item("item_moon_shard").has.assert_false();
    s.hero(aw).use_item_on("item_bloodthorn", foe).until_cast();
    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(200))
        .until_cast();
    let td_ms = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    let m_ms = s.checkpoint();
    s.unit(td_ms).attack(foe).until_hit_on(foe);
    s.advance(2.9.s());
    s.unit(td_ms).stop();
    s.advance(300.ms());
    s.observe_damage_since(m_ms, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Double with consumed Moon Shard lands 5 hits in 2.9s (~542 dmg)",
            525..=565,
        ));
}

/// Live Dota 7.42a (`build 7029`): overlapping Magnetic Fields from Main and Tempest Double do
/// NOT double-stack their +120 attack speed bonus (both give 1x +120 AS, not +240 AS).
#[test]
fn arc_warden_overlapping_magnetic_fields_do_not_double_stack_attack_speed() {
    let (mut s, [aw, foe]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::MAGNETIC_FIELD, 4), (Ab::TEMPEST_DOUBLE, 3)])
            .items(["item_relic", "item_relic"]),
        lina_at(350).items(["item_heart"; 3]),
    ]);

    // Control: ONE Magnetic Field (+120 AS -> 272 AS, interval 0.625s -> 6 hits in 3.2s).
    s.hero(aw)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(aw).attack(foe).until_hit_on(foe);
    s.advance(3.2.s());
    s.hero(aw).stop();
    s.advance(300.ms());
    s.observe_damage_since(m1, foe)
        .by_attack()
        .assert_in(Interval::data(
            "One Magnetic Field: 7 hits in 3.2s (~1285 dmg)",
            1200..=1360,
        ));

    // Wait for first field to expire, then cast Main + Double overlapping Magnetic Fields.
    s.advance(4.s());
    s.hero(aw).refresh_hero(true, true);
    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(-120))
        .until_cast();
    let td = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.hero(aw)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.unit(td)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    // Move Tempest Double far away so only Main attacks Lina during the measurement window.
    s.unit(td).at(arena_east(-1200)).hold();
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(aw).attack(foe).until_hit_on(foe);
    s.advance(3.2.s());
    s.hero(aw).stop();
    s.advance(300.ms());
    // Live 7029: still 1x +120 AS (~1285 dmg). Double-stacking (+240 AS) lands 9-10 hits (~1700+ dmg).
    s.observe_damage_since(m2, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Overlapping Magnetic Fields stay 1x +120 AS: 7 hits in 3.2s (~1285 dmg)",
            1200..=1360,
        ));
}

/// Live 7029: Arc Warden Flux (`6.0s`) ignores Status Resistance (does NOT abort at
/// `5.04s` against Sange & Yasha; `arc_warden/definition.rs` omits `.with_fixed_duration()`).
#[test]
fn flux_debuff_ignores_status_resistance() {
    use dotaoss_proto::{HeroId, ItemId};

    let (mut s, [aw, foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(7).learn(Ab::FLUX, 4),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(aw)
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    // 6.0s fixed duration: at +5.4s (> 5.04s SR-cut), Flux must still be active!
    s.advance(5.4.s());
    s.observe(foe).has_effect(Ef::FLUX_DEBUFF).assert_true();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

fn tempest_double(s: &mut TestServer, arc: SeatHandle, dx: i32) -> UnitHandle {
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(dx))
        .until_cast();
    s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0)
}

/// Live: a second double summoned 0.7 s after the first had used Dagon and Black King Bar came
/// with 14.0 s and 94.1 s left on them, as it keeps the cooldowns of its spells. The same holds
/// after the first is killed and after it runs out.
#[test]
#[ignore = "pv3 RED: a new Tempest Double has its item cooldowns reset"]
fn tempest_double_keeps_its_item_cooldowns_across_summons() {
    let (mut s, [arc, foe]) = arena([
        Seat::rad(Hero::ARC_WARDEN)
            .level(18)
            .learn(Ab::TEMPEST_DOUBLE, 3)
            .item("item_dagon_5"),
        Seat::dire(Hero::AXE).east(500).level(20).item("item_heart"),
    ]);
    let first = tempest_double(&mut s, arc, 100);
    s.unit(first).use_item_on("item_dagon_5", foe).until_cast();
    s.observe(first)
        .item("item_dagon_5")
        .cooldown
        .assert_in(Interval::data(
            "the first double's Dagon",
            14.0.s()..=15.1.s(),
        ));
    s.hero(arc).refresh_hero(true, true);
    let second = tempest_double(&mut s, arc, 100);
    s.advance(100.ms());
    s.observe(arc)
        .item("item_dagon_5")
        .cooldown
        .assert_eq(0.s());
    s.observe(second)
        .item("item_dagon_5")
        .cooldown
        .assert_in(Interval::data(
            "what is left of the first double's 15 s",
            13.0.s()..=14.9.s(),
        ));
}

fn neutral(s: &mut TestServer, seat: SeatHandle, kind: NeutralKind, at: Vec2) -> UnitHandle {
    s.spawn_unit(seat, Team::Neutral, DemoUnit::Neutral { id: kind.id() }, at)
}

/// Live: Flux dealt nothing to Axe while a neutral kobold stood 120 units from him, and all of its
/// damage once he was alone. The tooltip asks for "another enemy unit", which a neutral is.
#[test]
#[ignore = "pv3 RED: a neutral creep beside the target does not count as company for Flux"]
fn flux_deals_no_damage_beside_a_neutral_creep() {
    let (mut s, [arc, foe]) = arena([
        Seat::rad(Hero::ARC_WARDEN).level(10).learn(Ab::FLUX, 4),
        Seat::dire(Hero::AXE).east(500).level(20).item("item_heart"),
    ]);
    let kobold = neutral(&mut s, foe, NeutralKind::Kobold, arena_east(640));
    s.unit(kobold).stop();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(arc)
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    s.advance(1.7.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::FLUX)
        .assert_eq(0);
}

/// Live: Sven in a cyclone 140 units from the target muted Flux as Sven standing there does.
#[test]
#[ignore = "pv3 RED: a hero in a cyclone does not count as company for Flux"]
fn flux_deals_no_damage_beside_a_cycloned_hero() {
    let (mut s, [arc, foe, friend, caster]) = arena([
        Seat::rad(Hero::ARC_WARDEN).level(10).learn(Ab::FLUX, 4),
        Seat::dire(Hero::AXE).east(500).level(20).item("item_heart"),
        Seat::dire(Hero::SVEN).east(660),
        Seat::rad(Hero::LINA).offset(300, 300).item("item_cyclone"),
    ]);
    s.hero(caster)
        .use_item_on("item_cyclone", friend)
        .until_cast();
    s.wait_effect(friend, Ef::CYCLONE);
    let mark = s.checkpoint();
    s.hero(arc)
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    s.advance(1.2.s());
    s.observe(friend).has_effect(Ef::CYCLONE).assert_true();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::FLUX)
        .assert_eq(0);
}

/// Live: the double of an Arc Warden with a charged Spirit Vessel holds one without charges (Urn
/// of Shadows alike), while Magic Wand and Infused Raindrops come with theirs.
#[test]
#[ignore = "pv3 RED: a Tempest Double copies the charges of Spirit Vessel"]
fn tempest_double_gets_spirit_vessel_without_charges() {
    let (mut s, [arc, foe]) = arena([
        Seat::rad(Hero::ARC_WARDEN)
            .level(18)
            .learn(Ab::TEMPEST_DOUBLE, 3)
            .item("item_spirit_vessel"),
        Seat::dire(Hero::AXE).east(500),
    ]);
    s.hero(arc).hit(foe, 10_000, Dk::Pure);
    s.advance(500.ms());
    s.observe(arc)
        .item("item_spirit_vessel")
        .charges
        .assert_eq(2);
    let double = tempest_double(&mut s, arc, 100);
    s.observe(double)
        .item("item_spirit_vessel")
        .charges
        .assert_eq(0);
}

/// Live: the double killed Sven while Arc Warden stood 3000 units off: 317 gold for him and no
/// experience, as for the creeps it kills there.
#[test]
#[ignore = "pv3 RED: a hero kill of a far Tempest Double gives Arc Warden its experience"]
fn tempest_double_kills_a_hero_without_experience_for_a_far_arc_warden() {
    let (mut s, [arc, foe]) = arena([
        Seat::rad(Hero::ARC_WARDEN)
            .level(12)
            .learn(Ab::TEMPEST_DOUBLE, 2),
        Seat::dire(Hero::SVEN).east(500).level(8),
    ]);
    let double = tempest_double(&mut s, arc, 100);
    s.hero(arc).at(arena_offset(0, 3000));
    s.advance(100.ms());
    let (gold, experience) = (s.player(arc).gold(), s.observe(arc).xp.value());
    s.unit(double).hit(foe, 10_000, Dk::Pure);
    s.advance(100.ms());
    s.observe(foe).alive.assert_false();
    assert!(s.player(arc).gold() > gold + 100, "control: the kill pays");
    s.observe(arc).xp.assert_eq(experience);
}

/// Live: Hand of Midas in Arc Warden's hands gave 161 gold and 90 experience for a centaur, in the
/// double's hands 161 gold and none.
#[test]
#[ignore = "pv3 RED: Hand of Midas used by a Tempest Double gives Arc Warden experience"]
fn tempest_double_transmutes_without_experience_for_arc_warden() {
    let (mut s, [arc, _]) = arena([
        Seat::rad(Hero::ARC_WARDEN)
            .level(12)
            .learn(Ab::TEMPEST_DOUBLE, 2)
            .item("item_hand_of_midas"),
        Seat::dire(Hero::AXE).east(1500),
    ]);
    let double = tempest_double(&mut s, arc, 100);
    let centaur = neutral(
        &mut s,
        arc,
        NeutralKind::CentaurKhan,
        arena_offset(300, 200),
    );
    let (gold, experience) = (s.player(arc).gold(), s.observe(arc).xp.value());
    s.unit(double)
        .use_item_on("item_hand_of_midas", centaur)
        .until_cast();
    s.advance(200.ms());
    assert!(s.player(arc).gold() >= gold + 160, "control: Midas pays");
    s.observe(arc).xp.assert_eq(experience);
}

/// Live: a wraith left for an Axe under Shadow Blade whom nobody of its side saw, before and after.
#[test]
#[ignore = "pv3 RED: a Spark Wraith does not find an invisible enemy"]
fn spark_wraith_finds_an_invisible_enemy() {
    let (mut s, [arc, foe]) = arena([
        Seat::rad(Hero::ARC_WARDEN)
            .level(20)
            .learn(Ab::SPARK_WRAITH, 4),
        Seat::dire(Hero::AXE)
            .offset(700, 200)
            .level(20)
            .item("item_invis_sword"),
    ]);
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.advance(600.ms());
    assert!(!s.can_see(arc, foe), "control: Arc Warden does not see him");
    let mark = s.checkpoint();
    s.hero(arc)
        .cast_on(Ab::SPARK_WRAITH, arena_east(700))
        .until_cast();
    s.advance(4.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SPARK_WRAITH)
        .assert_gt(0);
}

/// Live: a double summoned with 3 stacks kept 3 through a rune of Arc Warden and one of its own,
/// while he went to 5. The gain is his: "Arc Warden gains +1.5 all attributes permanently".
#[test]
#[ignore = "pv3 RED: Runic Infusion feeds the Tempest Double as well"]
fn runic_infusion_raises_arc_warden_alone() {
    let (mut s, [arc, _]) = arena([
        Seat::rad(Hero::ARC_WARDEN)
            .level(18)
            .learn(Ab::TEMPEST_DOUBLE, 3),
        Seat::dire(Hero::AXE).offset(0, 2500),
    ]);
    let double = tempest_double(&mut s, arc, 100);
    let (main_hp, double_hp) = (
        s.observe(arc).max_hp.value(),
        s.observe(double).max_hp.value(),
    );
    s.grant_rune(arc, RuneKind::Haste);
    s.advance(100.ms());
    assert!(
        s.observe(arc).max_hp.value() > main_hp,
        "control: Arc Warden grew"
    );
    s.observe(double).max_hp.assert_eq(double_hp);
}

/// Live: under a field of rank 4 the 120 attack speed stayed as another Arc Warden laid one of
/// rank 2 over it.
#[test]
#[ignore = "pv3 RED: a weaker Magnetic Field takes the place of a stronger one"]
fn weaker_magnetic_field_does_not_cut_the_attack_speed_of_a_stronger_one() {
    let field = ab_key("arc_warden_magnetic_field");
    let (mut s, [strong, weak, _]) = arena([
        Seat::rad(Hero::ARC_WARDEN).level(20).learn(field, 4),
        Seat::rad(Hero::ARC_WARDEN)
            .offset(0, 200)
            .level(20)
            .learn(field, 2),
        Seat::dire(Hero::AXE).east(2400),
    ]);
    s.hero(strong).cast_on(field, arena_east(0)).until_cast();
    s.advance(500.ms());
    let speed = s.view(strong).attack_speed;
    s.hero(weak).cast_on(field, arena_east(0)).until_cast();
    s.advance(500.ms());
    assert_eq!(
        s.view(strong).attack_speed,
        speed,
        "attack speed under both fields"
    );
}

/// Live: with the Armlet of Arc Warden on, that of his double was on from its first tick, gave it
/// 25 strength over 0.6 seconds and the 500 health that goes with it: 593 of 1340 became 1071 of
/// 1840. Radiance and Power Treads came along as they were set too.
#[test]
#[ignore = "pv3 RED: the Armlet of a Tempest Double starts switched off"]
fn tempest_double_has_the_armlet_of_arc_warden_switched_on() {
    let (mut s, [arc, _]) = arena([
        Seat::rad(Hero::ARC_WARDEN)
            .level(16)
            .learn(Ab::TEMPEST_DOUBLE, 2)
            .item("item_armlet"),
        Seat::dire(Hero::AXE).east(2500),
    ]);
    s.hero(arc).use_item("item_armlet").until_cast();
    s.advance(1.s());
    s.expect_effect(arc, Ef::UNHOLY_STRENGTH);
    let double = tempest_double(&mut s, arc, 100);
    s.advance(1.s());
    assert!(
        s.unit_view(double).has_effect(Ef::UNHOLY_STRENGTH),
        "the double wears Unholy Strength"
    );
}
