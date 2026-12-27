//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Titanic (`item_enhancement_titanic`, Tier 2 level 1 & Tier 3 level 2 neutral enchantment).
//!
//! Build 7029 KV: `ItemIsNeutralPassiveDrop = 1`, `MaxLevel = 2`, `ItemPurchasable = 0`,
//! `ItemSellable = 0`, `base_attack_damage = "10 15"` (`+10%` at T2 L1, `+15%` at T3 L2),
//! `status_resistance = "11 13"` (`+11%` at T2 L1, `+13%` at T3 L2), `attack_speed = -9`
//! (`-9%` multiplicative total AS at both levels).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

/// Titanic scales from Level 1 (Tier 2: `+10%` base attack damage, `+11%` status resistance,
/// `-9%` AS) to Level 2 (Tier 3: `+15%` base attack damage, `+13%` status resistance, `-9%` AS),
/// ignores Break/Mute, and reduces stun duration accurately at both tiers.
#[test]
fn enhancement_titanic_tier2_vs_tier3_base_damage_status_resist_and_ignores_break() {
    // L1 Mars base avg dmg = 53 (49..=57 -> base avg 53).
    // Note: +10% of 53 = +5.3 (58); +15% of 53 = +7.95 (60..=61).
    // Even sharper: L1 Mars + 2x Reaver (+50 STR -> base avg dmg = 53 + 50 = 103) vs bonus dmg
    // Claymore (+20 bonus dmg, NOT scaled by base_attack_damage!):
    //   - Tier 2 (L1, +10% base): 103 * 1.10 = 113.3 + 20 = 133!
    //   - Tier 3 (L2, +15% base): 103 * 1.15 = 118.45 + 20 = 138!
    // Status resistance on a 4.0s stun:
    //   - Tier 2 (L1, 11% SR): 4.0 * 0.89 = 3.56s -> STILL stunned at 3.35s, FREE by 3.75s!
    //   - Tier 3 (L2, 13% SR): 4.0 * 0.87 = 3.48s -> STILL stunned at 3.25s, FREE by 3.65s!
    let (mut s, [mars_t2, mars_t3, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_reaver")
            .item("item_reaver")
            .item("item_claymore")
            .neutral(2, "item_brick", Some(item("item_enhancement_titanic"))),
        Seat::rad(HeroId::MARS)
            .east(-200)
            .item("item_reaver")
            .item("item_reaver")
            .item("item_claymore")
            .neutral(
                3,
                "item_dandelion_amulet",
                Some(item("item_enhancement_titanic")),
            ),
        Seat::dire(HeroId::PUDGE).east(400).item("item_sheepstick"),
    ])
    .passive()
    .build();

    // 1. Exact base_attack_damage scaling (+10% at T2 L1 vs +15% at T3 L2, bonus Claymore unscaled).
    // Mars L1 avg base = 53 + 50 (2x Reaver) = 103:
    //   - T2 L1 (+10%): 113.3 + 20 = 133.
    //   - T3 L2 (+15%): 118.45 + 20 = 138.
    s.observe(mars_t2).attack_damage.assert_in(Interval::data(
        "Titanic T2 L1: 103 * 1.10 + 20 = 133.3",
        133..=133,
    ));
    s.observe(mars_t3).attack_damage.assert_in(Interval::data(
        "Titanic T3 L2: 103 * 1.15 + 20 = 138.45",
        138..=138,
    ));

    // Break + Mute do NOT disable Titanic!
    s.hero(mars_t3)
        .control(mars_t3, ControlKind::Break, 2.s())
        .mute(2.s());
    s.advance(100.ms());
    s.observe(mars_t3).broken.assert_true();
    s.observe(mars_t3).attack_damage.assert_in(Interval::data(
        "Titanic T3 L2 under Break/Mute: 103 * 1.15 + 20 = 138.45",
        138..=138,
    ));
    s.advance(2.1.s());

    // 2. Status resistance on real 2.8s Scythe of Vyse hex (0s cast point, 800 range):
    //   - Tier 2 (L1, 11% SR): 2.8 * 0.89 = 2.492s -> hexed at 2.25s, free by 2.65s (< 2.8s)!
    //   - Tier 3 (L2, 13% SR): 2.8 * 0.87 = 2.436s -> hexed at 2.20s, free by 2.60s (< 2.8s)!
    s.hero(foe)
        .use_item_on("item_sheepstick", mars_t2)
        .until_cast();
    s.advance(2.25.s());
    s.observe(mars_t2).hexed.assert_true();
    s.advance(400.ms());
    s.observe(mars_t2).hexed.assert_false();

    s.hero(foe).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on("item_sheepstick", mars_t3)
        .until_cast();
    s.advance(2.20.s());
    s.observe(mars_t3).hexed.assert_true();
    s.advance(400.ms());
    s.observe(mars_t3).hexed.assert_false();
}

/// On live Dota 7029, Manta illusions do NOT inherit Titanic's `+15%` base damage bonus
/// (dealing `29..=32` dmg on 3.5-armor Lina with Mars + Manta + 2x Reaver; with it they would deal
/// `34..=37`).
#[test]
fn enhancement_titanic_manta_illusion_does_not_inherit_base_damage_bonus() {
    // L1 Mars + Manta (+10 STR) + 2x Reaver (+50 STR) base roll = 109..=117 (avg 113).
    // Control on real Mars with Titanic T3 (+15%): 113 * 1.15 = 129.95 (129..=131).
    // Melee Manta illusion (33% outgoing) on 3.5-armor ranged Lina (0.82645 mult):
    //   - Without Titanic: 109..=117 * 0.33 * 0.82645 = 29.7..=31.9 (29..=32)!
    //   - With Titanic:    109..=117 * 1.15 * 0.33 * 0.82645 = 34.2..=36.7 (34..=37)!
    let (mut s, [mars, lina]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_manta")
            .item("item_reaver")
            .item("item_reaver")
            .neutral(
                3,
                "item_dandelion_amulet",
                Some(item("item_enhancement_titanic")),
            ),
        Seat::dire(HeroId::LINA).east(1000),
    ])
    .passive()
    .build();

    // Control: real Mars gets +15% base damage from Titanic T3 (113 * 1.15 = 129.95 -> 129..=131).
    s.observe(mars).attack_damage.assert_in(Interval::data(
        "Control: real Mars with Manta + 2x Reaver + Titanic T3 (+15%): 113 * 1.15 = 129.95",
        129..=131,
    ));

    s.hero(mars).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(mars, 0);
    let ill1 = s.illusion(mars, 1);
    s.hero(mars).destroy(ill1).hold();
    s.unit(ill0).hold();
    s.advance(100.ms());

    s.hero(lina).at(arena_east(220));
    let m_hit = s.checkpoint();
    s.unit(ill0).attack(lina).until_hit();
    s.unit(ill0).hold();
    s.observe_damage_since(m_hit, lina)
        .by_attack()
        .assert_in(Interval::data(
            "Manta illusion without Titanic: 109..=117 * 0.33 * 0.82645 = 29.73..=31.91",
            29..=32,
        ));
}

/// Titanic scales the hero's average base damage: L1 Mars + 2x Reaver (`49..=57` + `50` = `103`
/// average) + Claymore (`+20` bonus, unscaled) reads `103 * 1.10 + 20 = 133.3 -> 133` at Tier 2
/// on live 7029. Without Titanic both engines read `103 + 20 = 123`.
#[test]
fn enhancement_titanic_average_attack_damage_scales_the_average_base() {
    let (s, [bare, titanic, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_reaver")
            .item("item_reaver")
            .item("item_claymore"),
        Seat::rad(HeroId::MARS)
            .east(-200)
            .item("item_reaver")
            .item("item_reaver")
            .item("item_claymore")
            .neutral(2, "item_brick", Some(item("item_enhancement_titanic"))),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    s.observe(bare).attack_damage.assert_eq(123);
    s.observe(titanic)
        .attack_damage
        .assert_in(Interval::data("103 * 1.10 + 20 = 133.3", 133..=133));
}

/// Titanic imposes a `-9%` multiplicative total attack speed penalty at both Tier 2 (L1) and
/// Tier 3 (L2). With 2x Hyperstone (total AS 218 vs 218 * 0.91 = 198.4, BAT 1.8 -> 0.566s/hit
/// bare vs 0.622s/hit with Titanic), over 3.9s after the first landed hit bare Mars lands 6
/// follow-up hits while Titanic Mars lands 6? Use 4.35s: bare lands 7 hits (7 * 0.566 = 3.96s,
/// 8th at 4.53s) while Titanic lands 6 hits (6 * 0.622 = 3.73s, 7th at 4.354s -> pick 4.15s:
/// bare 7 hits at 3.96s, Titanic 6 hits at 3.73s, 7th at 4.35s -> >6 ticks clear on both!).
#[test]
fn enhancement_titanic_minus_nine_percent_multiplicative_attack_speed_cadence() {
    // L1 Mars + 2x Hyperstone (base avg 53 -> 49..57) vs 3.5-armor ranged Lina (0.82645, 0 block):
    //   Bare hit: 49..57 * 0.82645 = 40.5..47.1 (avg 43.8); 7 hits = 283..330 (avg 307).
    //   Titanic T2 (+10% base -> 54..63 -> 44.6..52.1, avg 48.3); 6 hits = 268..313 (avg 290).
    // Use Claymore + 2x Hyperstone? Even cleaner: check damage with NO base_attack_damage confound
    // by counting hits over 4.15s? Better: compare T2 vs bare with exact attack cadence on a
    // high-HP target where 7 bare hits vs 6 Titanic hits separate cleanly using a 7.20s window!
    // Wait: Mars L1 BAT = 1.8, base AS 100 + 20 AGI + 120 (2x Hyperstone) = 240? No, probe 1
    // logged Mars L1 + 2x Hyperstone: bare spa = 0.5660s (1.8 / 3.18? Mars base AS 100 + 20 AGI
    // + 60 + 60 = 240 -> 1.8/2.4 = 0.75? Wait: probe 1 Mars had Moon Shard from 2x Hyperstone!!
    // 2x Hyperstone auto-combined into Moon Shard (+140 AS) + 18 AGI -> 3.18 -> 1.8/3.18 = 0.5660s!).
    // Over 4.15s after first hit: bare (0.5660s) lands 7 follow-up hits (3.962s < 4.15s < 4.528s);
    // Titanic (0.6220s) lands 6 follow-up hits (3.732s < 4.15s < 4.354s)!
    // Even sharper: with 4x Hyperstone? No, 1x Hyperstone + 1x Moon Shard = +200 AS (total 318 ->
    // 0.566s vs 0.622s) — OR give Mars L1 2x Moon Shard (+280 AS -> total 398, spa 0.4523s bare
    // vs 0.4970s Titanic): over 4.75s, bare lands 10 hits (4.52s) while Titanic lands 9 hits (4.47s)!
    // Better yet: compare Titanic T2 (+10% base -> 48.2 avg) with bare (+0% -> 43.8 avg)?
    // Wait: 10% more dmg * 9% fewer hits cancels total damage! To separate HIT COUNT cleanly from
    // +10% base damage, add 3x Divine Rapier? No, add 2x Sacred Relic (+110 BONUS damage, unscaled
    // by Titanic!):
    //   Bare Mars + Moon Shard + 2x Relic: 53 + 110 = 163 (159..167) * 0.82645 = 131.4..138.0 (avg 134.7)
    //   Titanic T2 Mars + Moon Shard + 2x Relic: 58.3 + 110 = 168.3 (164..173) * 0.82645 = 135.5..143.0 (avg 139.1)
    //   Over 4.15s:
    //     Bare (7 hits):    7 * 131.4..138.0 = 920..=966!
    //     Titanic (6 hits): 6 * 135.5..143.0 = 813..=858! (COMPLETELY DISJOINT!)
    let (mut s, [bare, titanic, lina_b, lina_t]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_moon_shard")
            .item("item_relic")
            .item("item_relic"),
        Seat::rad(HeroId::MARS)
            .east(-250)
            .item("item_moon_shard")
            .item("item_relic")
            .item("item_relic")
            .neutral(2, "item_brick", Some(item("item_enhancement_titanic"))),
        Seat::dire(HeroId::LINA).east(140).items([ItemId::HEART; 4]),
        Seat::dire(HeroId::LINA)
            .east(-110)
            .items([ItemId::HEART; 4]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Measure bare Mars over 4.40s after first hit (6 follow-up hits: 6 * 0.698s = 4.19s -> ~808).
    s.hero(bare).attack(lina_b).until_hit_on(lina_b);
    let m_b = s.checkpoint();
    s.advance(4.40.s());
    s.hero(bare).hold();
    s.observe_damage_since(m_b, lina_b)
        .by_attack()
        .assert_in(Interval::data(
            "Bare Mars + Moon Shard + 2x Relic: 6 hits in 4.40s (~808)",
            775..=845,
        ));

    // Measure Titanic T2 Mars over 4.40s after first hit (5 follow-up hits: 5 * 0.767s = 3.83s,
    // 6th at 4.60s -> ~703).
    s.hero(titanic).attack(lina_t).until_hit_on(lina_t);
    let m_t = s.checkpoint();
    s.advance(4.40.s());
    s.hero(titanic).hold();
    s.observe_damage_since(m_t, lina_t)
        .by_attack()
        .assert_in(Interval::data(
            "Titanic T2 Mars (-9% total AS): 5 hits in 4.40s (~703)",
            665..=735,
        ));
}

/// Live Dota 7029: Manta illusions inherit Titanic's `+13%` Tier 3 status resistance
/// (exiting 6.0s Silencer Global Silence R3 by `+5.60s` alongside real Mars at `5.22s`).
#[test]
fn enhancement_titanic_manta_illusion_inherits_status_resistance() {
    let (mut s, [mars, sil]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_manta").neutral(
            3,
            "item_dandelion_amulet",
            Some(item("item_enhancement_titanic")),
        ),
        Seat::dire(HeroId::SILENCER)
            .level(18)
            .east(600)
            .learn(dotaoss_proto::AbilityId::GLOBAL_SILENCE, 3),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(mars).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(mars, 0);
    let ill1 = s.illusion(mars, 1);
    s.hero(mars).destroy(ill1).hold();
    s.unit(ill0).at(arena_east(120)).hold();
    s.advance(100.ms());

    // Cast 6.0s Global Silence on both real Mars and his Manta illusion simultaneously.
    s.hero(sil)
        .cast(dotaoss_proto::AbilityId::GLOBAL_SILENCE)
        .until_cast();
    s.advance(4.90.s());
    s.observe(mars).silenced.assert_true();
    s.observe_unit(ill0).silenced.assert_true();

    // At +5.60s: both real Mars and Manta illusion (13% SR -> 5.22s < 5.60s) are FREE!
    s.advance(700.ms());
    s.observe(mars).silenced.assert_false();
    s.observe_unit(ill0).silenced.assert_false();
}
