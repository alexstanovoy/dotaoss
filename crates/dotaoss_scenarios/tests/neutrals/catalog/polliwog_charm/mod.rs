//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Polliwog Charm (`item_polliwog_charm`, Tier 1).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId, ControlKind, Fixed, HeroId, Target};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn polliwog_charm_ally_regen_timeline_1000_cast_range_and_dispel() {
    // Polliwog Charm (`item_polliwog_charm`, Tier 1):
    //   Active (`CD 35s`, `0 mana`, `cast_range 1000`, `IMMEDIATE | UNIT_TARGET | FRIENDLY`):
    //     +8 HP/s regen for 14.0s (+10% MS in water).
    //   Pair with `item_enhancement_mystical` T1 (+0.8 mana/s -> zero HP/HP-regen/MS confounds).
    // Lion L1: base HP 560, base HP regen 2.3/s -> with Polliwog Charm = 10.3 HP/s!
    //   Over 5.0s from 150 HP: 150 + 51.5 = 201..203 HP (control without charm: +11.5 = 161..162).
    //   At t=10s (active): still regens 10.3/s; after 14.0s expiry (t=15s..20s): back to 2.3/s (+11.5)!
    let (mut s, [caster, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            1,
            "item_polliwog_charm",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::rad(HeroId::LION).level(1).east(900),
        Seat::dire(HeroId::LION).level(1).east(1300),
    ])
    .passive()
    .build();

    // Cast on ally at 900u (<= 1000u cast range): ZERO walking, 0 mana spent, 35s CD!
    s.set_hp(ally, 150);
    s.hero(caster).use_neutral_on(ally).until_cast();
    s.observe(caster).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Polliwog Charm 1000u cast range reaches 900u without walking",
            fx(0)..=fx(1),
        ),
    );
    s.observe(caster).mana.assert_eq(303);
    s.observe(caster)
        .item("item_polliwog_charm")
        .cooldown
        .assert_in(Interval::data("Polliwog Charm 35s CD", 34.5.s()..=35.0.s()));

    // First 5.0s of 14.0s duration: +10.3/s * 5s = +51.5 HP (150 -> 201..203).
    s.advance(5.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Polliwog Charm regen 0..5s: 150 + 10.3 * 5 = 201.5",
        200..=203,
    ));

    // Mid-duration (5..10s): still active (+51.5 more -> 252..255).
    s.advance(5.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Polliwog Charm regen 5..10s: 201.5 + 51.5 = 253",
        251..=255,
    ));

    // Wait past 14.0s expiry (to t=15s), reset HP to 200, advance 5s -> base 2.3/s only (+11.5 -> 211..213)!
    s.advance(5.s());
    s.set_hp(ally, 200);
    s.advance(5.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "After 14s Polliwog Charm expiry: base 2.3/s * 5s from 200 = 211.5",
        210..=213,
    ));

    // Basic dispel on ally strips Polliwog Charm buff immediately -> regens only base 2.3/s!
    s.hero(caster).refresh();
    s.set_hp(ally, 200);
    s.advance(100.ms());
    s.hero(caster).use_neutral_on(ally).until_cast();
    s.dispel(ally, false, true);
    s.advance(5.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Basic dispel removes Polliwog Charm buff: base 2.3/s * 5s from 200 = 211.5",
        210..=214,
    ));
}

#[test]
fn polliwog_charm_water_movespeed_in_slardar_puddle_silence_and_enemy_reject() {
    // 1. Inside water (Slardar Aghs Slithereen Crush puddle): Polliwog Charm adds +10% MS
    //    (Lion 290 * 1.10 = 319 MS; dry land stays 290 MS!).
    // 2. Silence allows cast; enemy target is rejected.
    let (mut s, [caster, slardar, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            1,
            "item_polliwog_charm",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::rad(HeroId::SLARDAR)
            .level(6)
            .east(120)
            .learn(AbilityId::SLITHEREEN_CRUSH, 1)
            .scepter(),
        Seat::dire(HeroId::LION).level(1).east(500),
    ])
    .passive()
    .build();

    // Dry land control + Silence check: Silenced hero can self-cast Polliwog Charm (stays 290 MS on dry land).
    s.hero(caster)
        .control(Target::None, ControlKind::Silence, 2.s());
    s.hero(caster).use_neutral_on(caster).until_cast();
    s.advance(100.ms());
    s.observe(caster).move_speed.assert_eq(fx(290));

    // Slardar Scepter Crush creates a water puddle covering ARENA_WEST (radius 550 > 120u) -> +10% MS = 319!
    s.hero(slardar)
        .cast(AbilityId::SLITHEREEN_CRUSH)
        .until_cast();
    s.advance(200.ms());
    s.observe(caster).move_speed.assert_eq(fx(319));

    // Enemy target rejected (hard-stopping check last).
    s.hero(caster).refresh();
    s.advance(100.ms());
    s.hero(caster)
        .try_use_item_on("item_polliwog_charm", foe)
        .expect_any_rejected();
}

#[test]
fn polliwog_charm_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`IMMEDIATE | UNIT_TARGET` without `IGNORE_CHANNEL`): Polliwog Charm stays
    // ready mid-channel, the caster teleports, and the charm goes off on landing (35s cooldown read
    // 34.7s 0.3s after landing).
    // Control: the same self-cast outside a channel goes on its 35s cooldown at once in both
    // engines.
    let (mut s, [caster, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_tpscroll")
            .neutral(
                1,
                "item_polliwog_charm",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::LION).level(1).east(900),
    ])
    .passive()
    .build();

    s.hero(caster).use_neutral_on(caster).until_cast();
    s.observe(caster)
        .item("item_polliwog_charm")
        .cooldown
        .assert_in(Interval::data(
            "Polliwog Charm 35s cooldown starts at once outside a channel",
            34.9.s()..=35.s(),
        ));
    s.hero(caster).refresh();
    s.advance(100.ms());
    s.hero(caster)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(caster).use_neutral_on(caster);
    s.advance(800.ms());
    s.observe(caster)
        .item("item_polliwog_charm")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.3.s());
    s.observe(caster).pos.assert_outside(ARENA_WEST, fx(1000));
}

#[test]
fn polliwog_charm_blocked_by_mute() {
    let (mut s, [caster, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            1,
            "item_polliwog_charm",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::LION).level(1).east(400),
    ])
    .passive()
    .build();

    s.hero(caster).mute(2.s());
    s.advance(100.ms());
    s.hero(caster)
        .try_use_item_on("item_polliwog_charm", caster)
        .expect_any_rejected();
}

#[test]
fn polliwog_charm_persists_through_hero_damage_and_targets_allied_creep() {
    // Polliwog Charm (`item_polliwog_charm`): Ribbit buff (+8 HP regen, +10% water MS for 14s)
    // does NOT break on hero damage (unlike Healing Salve) and can target allied creeps
    // (`DOTA_UNIT_TARGET_BASIC`).
    let (mut s, [caster, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral(
            1,
            "item_polliwog_charm",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::rad(HeroId::AXE)
            .level(1)
            .east(200)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LION).level(1).east(400),
    ])
    .passive()
    .build();

    s.set_hp(ally, 300);
    s.advance(100.ms());
    s.hero(caster)
        .use_item_on("item_polliwog_charm", ally)
        .until_cast();
    s.advance(100.ms());
    // Hero Pure damage (50) does NOT cancel Polliwog Charm regen!
    s.hero(foe)
        .damage_on(ally, 50, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    let hp_after_hit = s.observe(ally).hp;
    s.advance(3.0.s());
    // Base Axe regen (~3.0/s) + 8.0/s Polliwog Charm = ~11/s -> ~33 HP over 3.0s!
    (s.observe(ally).hp - hp_after_hit).assert_in(Interval::data(
        "Polliwog Charm continues regenerating (+8/s) after hero damage",
        30..=38,
    ));

    // Allied lane creep target (`DOTA_UNIT_TARGET_BASIC`) succeeds and puts charm on 35s CD!
    s.hero(caster).refresh_hero(true, true);
    let creep = s.spawn_demo_melee_creep(caster, dotaoss_proto::Team::Radiant, arena_east(120));
    s.unit(creep).hold();
    s.hero(caster)
        .use_item_on("item_polliwog_charm", creep)
        .until_cast();
    s.observe(caster)
        .item("item_polliwog_charm")
        .cooldown
        .assert_in(Interval::data(
            "Polliwog Charm 35s CD on allied creep",
            34.5.s()..=35.0.s(),
        ));
}
