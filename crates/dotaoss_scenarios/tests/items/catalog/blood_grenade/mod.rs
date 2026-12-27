//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Blood Grenade (`item_blood_grenade`).
//!
//! Build 7029 KV: cost `50`, `ItemStackable = 1`, `ItemStackableMax = 2`, `ItemStockInitial = 2`,
//! `ItemStockMax = 3`, `ItemStockTime = 150`, `AbilityCastRange = 900`, `AbilityCastPoint = 0.2`,
//! `AbilityHealthCost = 75`, `AbilityCooldown = 10`, `AbilitySharedCooldown = "blood_grenade"`,
//! `bonus_health = 50` per charge, `speed = 1100`, `radius = 300` (`affected_by_aoe_increase = 1`),
//! `movespeed_slow = -15`, `impact_damage = 50`, `damage_over_time = 15`, `tick_rate = 1`,
//! `debuff_duration = 5`, `DONT_PROC_OTHER_ABILITIES`.

mod legacy_non_vscript;

use dotaoss_proto::{EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, fixed};

/// Blood Grenade grants `+50` max HP per charge (`+100` for a 2-stack), spends `75` HP non-lethally
/// (floor 1 HP), enters `10s` CD, lands `50` magical impact damage + `-15%` slow + `5 × 15`
/// magical DoT (`125` total magical), and does NOT proc enemy Magic Stick.
#[test]
fn blood_grenade_stack_hp_non_lethal_cost_timeline_dot_slow_and_no_stick() {
    // Caster: L1 Mars (660 HP; +1 Blood Grenade = 710, +2 stack = 760).
    // Target: L1 Sven (16 INT -> 27.0% base MR -> 0.73 mult; MS 325 -> -15% = 276.25) with Magic Stick!
    // Flight 550u at 1100 u/s = 0.50s + 0.20s cast point = 0.70s impact!
    // Damage on 27% MR (0.73):
    // - Impact (50): 36.5 -> 36..=37.
    // - Each 1s DoT tick (15): 10.95 -> ~11.
    // - After 2 ticks (+2.5s post-impact): 80 * 0.73 = 58.4 -> 57..=60.
    // - After all 5 ticks (+5.5s post-impact): 125 * 0.73 = 91.25 -> 90..=93.
    let (mut s, [mars, sven]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_blood_grenade"),
        Seat::dire(HeroId::SVEN).east(550).item("item_magic_stick"),
    ])
    .passive()
    .build();
    // Grant 2nd stack charge after build so VScript exporter emits both AddItemByName calls.
    s.hero(mars).item("item_blood_grenade");
    s.advance(100.ms());

    // 2-stack grants +100 max HP (660 + 100 = 760) and 2 charges.
    s.observe(mars).max_hp.assert_eq(760);
    s.observe(mars)
        .item("item_blood_grenade")
        .charges
        .assert_eq(2);

    // Throw at Sven (550u away): costs 75 HP, drops to 1 charge (+50 HP -> 710), enters 10s CD.
    let m = s.checkpoint();
    s.hero(mars)
        .use_item_on("item_blood_grenade", arena_east(550))
        .until_cast();
    s.observe(mars).max_hp.assert_eq(710);
    s.observe(mars)
        .item("item_blood_grenade")
        .charges
        .assert_eq(1);
    s.observe(mars)
        .item("item_blood_grenade")
        .cooldown
        .assert_in(Interval::data("Blood Grenade 10s CD", 9.5.s()..=10.0.s()));
    // Does NOT grant Magic Stick charge (`DONT_PROC_OTHER_ABILITIES`).
    s.observe(sven)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);

    // Mid-flight at 0.25s post-cast (projectile at ~275u): 0 damage, no debuff yet.
    s.advance(250.ms());
    s.observe(sven).has_effect(Ef::BLOOD_GRENADE).assert_false();
    s.observe_damage_since(m, sven)
        .by_item("item_blood_grenade")
        .assert_eq(0);

    // Just after impact (0.70s post-cast -> 0.20s after impact): impact damage + -15% slow active!
    s.advance(450.ms());
    s.observe(sven).has_effect(Ef::BLOOD_GRENADE).assert_true();
    s.observe(sven)
        .move_speed
        .assert_eq(Fixed::from_ratio(325 * 85, 100));
    s.observe_damage_since(m, sven)
        .by_item("item_blood_grenade")
        .assert_in(Interval::data("Impact 50 * 0.73 = 36.5", 36..=37));

    // Mid-beat after 2 DoT ticks (+2.2s): 50 + 2*15 = 80 * 0.73 = 58.4.
    s.advance(2.2.s());
    s.observe(sven).has_effect(Ef::BLOOD_GRENADE).assert_true();
    s.observe_damage_since(m, sven)
        .by_item("item_blood_grenade")
        .assert_in(Interval::data(
            "Impact + 2 DoT ticks: 80 * 0.73 = 58.4",
            57..=60,
        ));

    // Past 5s debuff expiry (+3.4s -> 5.8s post-impact): debuff gone, MS back to 325, 5 DoT ticks total!
    s.advance(3.4.s());
    s.observe(sven).has_effect(Ef::BLOOD_GRENADE).assert_false();
    s.observe(sven).move_speed.assert_eq(fixed!(325));
    s.observe_damage_since(m, sven)
        .by_item("item_blood_grenade")
        .assert_in(Interval::data(
            "Impact + 5 DoT ticks: 125 * 0.73 = 91.25",
            90..=93,
        ));

    // Wait out remaining CD, set caster HP to 30 (< 75 HP cost): throwing is NON-LETHAL (leaves
    // caster alive at >= 1 HP) and deletes the item at 0 charges!
    s.advance(4.2.s());
    s.hero(mars).set_vitals(Some(30), None);
    s.hero(mars)
        .use_item_on("item_blood_grenade", arena_east(200))
        .until_cast();
    s.observe(mars).alive.assert_true();
    s.observe(mars).hp.assert_in(Interval::data(
        "Non-lethal 75 HP cost from 30 HP floors at 1 HP (+ ~0.3 regen)",
        1..=3,
    ));
    s.observe(mars)
        .item("item_blood_grenade")
        .has
        .assert_false();
    s.observe(mars).max_hp.assert_eq(660);
}

/// Blood Grenade AoE (`300u` base, `360u` with Gleipnir `+60` AoE), Basic dispel, BKB block,
/// Linken's ignore, Silence vs Mute, and backpack/drop.
#[test]
fn blood_grenade_aoe_gleipnir_dispel_bkb_linkens_mute_and_silence() {
    let (mut s, [mars, sven]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_blood_grenade"),
        Seat::dire(HeroId::SVEN)
            .east(640)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // Target at 640u, throw at 300u -> 340u away (> 300u bare radius): misses Sven!
    let m_miss = s.checkpoint();
    s.hero(mars)
        .use_item_on("item_blood_grenade", arena_east(300))
        .until_cast();
    s.advance(600.ms());
    s.observe(sven).has_effect(Ef::BLOOD_GRENADE).assert_false();
    s.observe_damage_since(m_miss, sven)
        .by_item("item_blood_grenade")
        .assert_eq(0);

    // Equip Gleipnir (+60 AoE -> 360u radius), refresh CD -> throwing at 300u hits Sven at 640u (340u away),
    // ignores Linken's Sphere (CD stays 0), and Basic dispel removes debuff cleanly!
    s.hero(mars)
        .item("item_gungir")
        .item("item_blood_grenade")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(mars)
        .use_item_on("item_blood_grenade", arena_east(300))
        .until_cast();
    s.advance(600.ms());
    s.observe(sven).has_effect(Ef::BLOOD_GRENADE).assert_true();
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());

    // Basic dispel removes Blood Grenade debuff.
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven).has_effect(Ef::BLOOD_GRENADE).assert_false();

    // Active BKB (Debuff Immunity) leaves Blood Grenade debuff dormant: slow is blocked
    // (MS stays 325), while BKB's +60% magic resist reduces 50 impact dmg on 27% MR Sven to
    // 50 * 0.73 * 0.40 = 14.6 (14..=15).
    s.hero(mars)
        .item("item_blood_grenade")
        .refresh_hero(true, true);
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(mars)
        .use_item_on("item_blood_grenade", arena_east(640))
        .until_cast();
    s.advance(900.ms());
    s.observe(sven).has_effect(Ef::BLOOD_GRENADE).assert_true();
    s.observe(sven).move_speed.assert_eq(fixed!(325));
    s.observe_damage_since(m_bkb, sven)
        .by_item("item_blood_grenade")
        .assert_in(Interval::data(
            "Impact under BKB (+60% MR on 27% MR Sven): 50 * 0.73 * 0.40 = 14.6",
            14..=15,
        ));

    // Mute blocks throwing; Silence does NOT block throwing!
    s.hero(mars)
        .item("item_blood_grenade")
        .refresh_hero(true, true)
        .mute(2.s());
    s.advance(100.ms());
    s.hero(mars)
        .try_use_item_on("item_blood_grenade", arena_east(200))
        .allow_rejected();
    s.advance(100.ms());
    s.observe(mars).item("item_blood_grenade").has.assert_true();

    s.advance(2.1.s());
    s.hero(mars)
        .control(mars, dotaoss_proto::ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(mars).silenced.assert_true();
    s.hero(mars)
        .use_item_on("item_blood_grenade", arena_east(200))
        .until_cast();
    s.observe(mars)
        .item("item_blood_grenade")
        .has
        .assert_false();

    // Drop loses +50 HP bonus immediately.
    s.hero(mars).item("item_blood_grenade");
    s.advance(100.ms());
    s.hero(mars).drop_item("item_blood_grenade", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars)
        .item("item_blood_grenade")
        .has
        .assert_false();
}

/// Tempest Double does not copy Blood Grenade (`IsTempestDoubleClonable = 0`), though it copies the
/// Ogre Axe beside it.
#[test]
fn blood_grenade_is_not_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_blood_grenade", false);
}

#[test]
fn blood_grenade_aeon_disk_trigger_dispels_debuff_and_active_cb_cuts_duration() {
    // Live Dota 7.42a build 7029:
    // 1. When Blood Grenade impact triggers Aeon Disk's Combo Breaker, the strong dispel removes
    //    `modifier_item_blood_grenade_debuff` immediately (Lion stays at 290 MS).
    // 2. When a second Blood Grenade lands while Combo Breaker (+75% status resist) is already
    //    active, the debuff applies for 5s * 25% = 1.25s (active at +0.5s, gone by +1.6s).
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blood_grenade"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_aeon_disk")
            .item("item_heart"),
    ])
    .passive()
    .build();
    // Wait past Aeon Disk's 6s initial buy cooldown.
    s.advance(6.5.s());
    // Lion L1 (560) + Aeon Disk (+250) + Heart (+700) = 1510 max HP -> 70% threshold = 1057.
    s.set_hp(foe, 1067);
    s.hero(mars)
        .use_item_on("item_blood_grenade", arena_east(350))
        .until_cast();
    s.advance(500.ms());
    s.observe(foe).has_effect(Ef::AEON_DISK_BUFF).assert_true();
    s.observe(foe).has_effect(Ef::BLOOD_GRENADE).assert_false();
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(290));

    // Second Blood Grenade while Combo Breaker (+75% status resist) is active -> 1.25s debuff.
    s.hero(mars)
        .item("item_blood_grenade")
        .refresh_hero(true, true);
    s.hero(mars)
        .use_item_on("item_blood_grenade", arena_east(350))
        .until_cast();
    s.advance(700.ms());
    s.observe(foe).has_effect(Ef::BLOOD_GRENADE).assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Lion 290 * 0.85 = 246.5 MS",
        Fixed::from_ratio(2460, 10)..=Fixed::from_ratio(2470, 10),
    ));
    s.advance(1.2.s());
    s.observe(foe).has_effect(Ef::BLOOD_GRENADE).assert_false();
}

#[test]
fn blood_grenade_hits_invisible_enemy_and_upgrades_to_bloodslinger() {
    // 1. Blood Grenade area impact damages and debuffs invisible enemies.
    // 2. Blood Grenade + Sage's Mask + 2x Mantle of Intelligence + Recipe upgrades to Bloodslinger.
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blood_grenade"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_invis_sword")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.observe(foe).invisible.assert_true();

    let mark = s.checkpoint();
    s.hero(mars)
        .use_item_on("item_blood_grenade", arena_east(350))
        .until_cast();
    s.advance(500.ms());
    s.observe(foe).has_effect(Ef::BLOOD_GRENADE).assert_true();
    s.observe_damage_since(mark, foe)
        .by_item("item_blood_grenade")
        .assert_in(Interval::data(
            "impact on invisible Lion: 50 * 0.73 = 36.5",
            36..=38,
        ));

    // Upgrade to Bloodslinger: Blood Grenade + Sage's Mask + 2x Mantle + Recipe.
    s.hero(mars)
        .item("item_blood_grenade")
        .item("item_sobi_mask")
        .item("item_mantle")
        .item("item_mantle")
        .item("item_recipe_bloodslinger");
    s.advance(200.ms());
    s.observe(mars).item("item_bloodslinger").has.assert_true();
    s.observe(mars)
        .item("item_blood_grenade")
        .has
        .assert_false();
}
