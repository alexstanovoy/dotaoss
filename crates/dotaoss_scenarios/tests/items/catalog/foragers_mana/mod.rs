//! Comprehensive parity tests for Forager's Mana (`item_foragers_mana`).
//!
//! Verified against live Dota 7.42a (`build 7029`): passive `+2` INT (`+24` max mana), instant
//! consumption restoring `50 + 5%` of target's `max_mana` (self or ally within `400u`), stack
//! decrement & deletion at 0 charges, backpack/drop stripping passive INT, controls (Mute blocks,
//! Silence/Root allow), and `IMMEDIATE` mid-TP Scroll channel behavior.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Passive `+2` INT (`+24` max mana on Pudge L1: `267 -> 291`), stacking check on 2nd charge,
/// instant self-consumption restoring `50 + 5%` max mana, and deletion at 0 charges.
#[test]
fn foragers_mana_passive_int_stack_consume_and_deletion() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_foragers_mana"),
        sven_at(500),
    );
    s.observe(pudge)
        .item("item_foragers_mana")
        .has
        .assert_true();
    s.observe(pudge)
        .item("item_foragers_mana")
        .charges
        .assert_eq(1);
    // +2 INT -> +24 max_mana (267 -> 291).
    s.observe(pudge).max_mana.assert_eq(291);

    // Grant a 2nd Forager's Mana (stacks to 2 charges): check whether bonus INT stays flat +2 (291).
    s.hero(pudge).item("item_foragers_mana");
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_foragers_mana")
        .charges
        .assert_eq(2);
    s.observe(pudge).max_mana.assert_eq(291);

    // Consume 1 charge at 50 mana -> restores 50 + 5% * 291 = 64.55 -> 114..=116 mana; charges 2 -> 1.
    s.hero(pudge).set_vitals(None, Some(50));
    s.hero(pudge).use_item("item_foragers_mana").until_cast();
    s.observe(pudge)
        .item("item_foragers_mana")
        .charges
        .assert_eq(1);
    s.observe(pudge)
        .mana
        .assert_in(Interval::data("50 + (50 + 5% * 291) = 114.55", 114..=116));

    // Consume final charge -> item deleted and max_mana returns to 267.
    s.hero(pudge).use_item("item_foragers_mana").until_cast();
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_foragers_mana")
        .has
        .assert_false();
    s.observe(pudge).max_mana.assert_eq(267);
}

/// Ally targeting within `400u` restores `50 + 5%` of ally's `max_mana` (on Lina L1 `411` max
/// mana: `50 + 20.55 = 70.55`), backpack strips `+2` INT, and Mute blocks while Silence + Root
/// allow consumption.
#[test]
fn foragers_mana_ally_target_backpack_and_controls() {
    let (mut s, [carrier, ally, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_foragers_mana"),
        Seat::rad(Hero::LINA).east(350),
        sven_at(800),
    ]);
    s.observe(carrier).max_mana.assert_eq(291);

    // 1. Backpack removes +2 INT (291 -> 267); unbackpack past 6s mute restores 291.
    s.hero(carrier).backpack("item_foragers_mana", 0);
    s.advance(0.1.s());
    s.observe(carrier).max_mana.assert_eq(267);
    s.hero(carrier).unbackpack("item_foragers_mana", 0);
    s.advance(6.2.s());
    s.observe(carrier).max_mana.assert_eq(291);

    // Grant 2nd charge post-unbackpack so we can test Mute rejection + ally cast cleanly.
    s.hero(carrier).item("item_foragers_mana");
    s.advance(0.1.s());
    s.observe(carrier)
        .item("item_foragers_mana")
        .charges
        .assert_eq(2);

    // 2. Mute blocks; Silence + Root allow ally cast within 400u (50 + 5% * 411 = 70.55 on Lina).
    s.hero(carrier).mute(2.s());
    s.advance(0.1.s());
    s.hero(carrier)
        .try_use_item("item_foragers_mana")
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(carrier)
        .item("item_foragers_mana")
        .charges
        .assert_eq(2);
    s.advance(2.0.s());

    s.hero(ally).set_vitals(None, Some(50));
    s.hero(carrier)
        .control(carrier, dotaoss_proto::ControlKind::Silence, 2.s())
        .root_self(2.s());
    s.advance(0.1.s());
    s.hero(carrier)
        .use_item_on("item_foragers_mana", ally)
        .until_cast();
    s.observe(carrier)
        .item("item_foragers_mana")
        .charges
        .assert_eq(1);
    s.observe(ally)
        .mana
        .assert_in(Interval::data("50 + (50 + 5% * 411) = 120.55", 119..=123));
}

/// Forager's Mana (`IMMEDIATE`, no `IGNORE_CHANNEL`) ordered mid-TP Scroll channel: in live Dota
/// 7.42a (`build 7029`), consumption is deferred during TP (`has_item == true` mid-TP) and TP
/// completes to Radiant fountain. Control: Phase Boots (`IGNORE_CHANNEL`) ordered mid-TP keep the
/// channel in both engines.
#[test]
fn foragers_mana_mid_tp_scroll_channel() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).items(["item_foragers_mana", "item_tpscroll"]),
        sven_at(500),
    );
    super::phase_boots_keep_tp_channel(&mut s, pudge);
    s.hero(pudge).set_vitals(None, Some(150));

    let home = s.fountain_pos(Team::Radiant);
    s.hero(pudge).use_item_on("item_tpscroll", home);
    s.advance(0.6.s());
    s.hero(pudge)
        .try_use_item("item_foragers_mana")
        .allow_rejected();
    s.advance(0.2.s());
    // Mid-TP: stays deferred (item still present with 1 charge while TP channels).
    s.observe(pudge)
        .item("item_foragers_mana")
        .has
        .assert_true();
    s.advance(3.2.s());

    // Post-TP: TP completed to Radiant fountain.
    s.observe(pudge)
        .pos
        .assert_outside(ARENA_WEST, fixed!(1000));
}

/// Live Dota 7029: consuming Forager's Mana breaks Shadow Blade invisibility, and Manta illusions
/// inherit its +2 passive INT (+24 max mana).
#[test]
fn foragers_mana_breaks_shadow_blade_and_manta_illusion_inherits_int() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).items(["item_invis_sword", "item_manta", "item_foragers_mana"]),
        sven_at(700),
    );
    // Pudge L1 (267) + Manta (+10 INT = 120) + Forager's Mana (+2 INT = 24) = 411 max mana.
    s.observe(pudge).max_mana.assert_eq(411);
    s.hero(pudge).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(pudge, 0);
    s.observe(ill).max_mana.assert_eq(411);

    // Consuming Forager's Mana breaks Shadow Blade invisibility.
    s.hero(pudge).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.observe(pudge).invisible.assert_true();
    s.hero(pudge).use_item("item_foragers_mana").until_cast();
    s.advance(100.ms());
    s.observe(pudge).invisible.assert_false();
}
