//! Comprehensive parity tests for Balmhook (`item_balmhook`, Tier 3 Neutral Artifact).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Tier 3 Neutral Artifact (unpurchasable, unsellable, 10 Madstone at 30:00+).
//! - Passive trigger on casting a targeted spell on an allied hero (including self-cast): grants
//!   `Ef::BALMHOOK_PROTECTION` (`+12` HP/s regen for `12.0s`; Dormant Curio boosts
//!   `bonus_health_regen` by `+30%` to `+15.6` HP/s, tested in `legacy_non_vscript.rs`).
//! - Enemy-targeted spells do NOT trigger Balmhook; ignores Break & Mute; basic-dispellable by
//!   Nullifier; purely passive (non-activatable).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Casting a friendly-targeted spell (Omniknight Purification on self OR on an allied hero)
/// triggers `Ef::BALMHOOK_PROTECTION` granting `+12` HP/s over `12s` (multi-beat timeline +
/// expiry); enemy-targeted spells (Zeus Arc Lightning) do NOT trigger Balmhook; Break & Mute do
/// not disable it; enemy Nullifier basic-dispels it.
#[test]
fn balmhook_ally_and_self_cast_regen_timeline_enemy_exclusion_dispel_and_break_mute() {
    // Lina L1 base HP regen = 2.35/s (21 STR * 0.1 + 0.25):
    // - With Balmhook (+12 HP/s): 14.35/s -> 4s = +57.4 HP, 8s = +114.8 HP.
    let (mut s, [omni, zeus_ally, ally, foe]) = arena_passive([
        Seat::rad(Hero::OMNIKNIGHT)
            .level(1)
            .learn(Ab::PURIFICATION, 1)
            .neutral(3, "item_balmhook", None),
        Seat::rad(Hero::ZEUS)
            .offset(0, 180)
            .level(1)
            .learn(Ab::ARC_LIGHTNING, 1)
            .neutral(3, "item_balmhook", None),
        Seat::rad(Hero::LINA).east(200),
        Seat::dire(Hero::LINA).east(600).item("item_nullifier"),
    ]);

    // 1. Self-cast Purification triggers Balmhook Protection on caster (verified live 7029).
    s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
    s.advance(100.ms());
    s.observe(omni)
        .has_effect(Ef::BALMHOOK_PROTECTION)
        .assert_true();

    // 2. Negative control: enemy-targeted spell (Arc Lightning) does NOT trigger Balmhook on
    //    either caster or target.
    s.hero(zeus_ally)
        .cast_on(Ab::ARC_LIGHTNING, foe)
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe(zeus_ally)
        .has_effect(Ef::BALMHOOK_PROTECTION)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::BALMHOOK_PROTECTION)
        .assert_false();

    // 3. Ally-cast Purification triggers Balmhook Protection on ally (+12 HP/s for 12s);
    //    multi-beat timeline + expiry!
    s.hero(omni).refresh_hero(true, true);
    s.hero(omni).cast_on(Ab::PURIFICATION, ally).until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::BALMHOOK_PROTECTION)
        .assert_true();

    s.hero(ally).set_vitals(Some(100), None);

    // Beat 1 (t=4s): 100 + 4*14.35 = 157.4!
    s.advance(4.s());
    s.observe(ally)
        .has_effect(Ef::BALMHOOK_PROTECTION)
        .assert_true();
    s.observe(ally).hp.assert_in(Interval::data(
        "Balmhook +12 HP/s after 4s (100 + 57.4 = 157)",
        155..=161,
    ));

    // Beat 2 (t=8s): 100 + 8*14.35 = 214.8!
    s.advance(4.s());
    s.observe(ally)
        .has_effect(Ef::BALMHOOK_PROTECTION)
        .assert_true();
    s.observe(ally).hp.assert_in(Interval::data(
        "Balmhook +12 HP/s after 8s (100 + 114.8 = 215)",
        211..=219,
    ));

    // Beat 3 (t=12.4s, past 12s duration): buff expired!
    s.advance(4.4.s());
    s.observe(ally)
        .has_effect(Ef::BALMHOOK_PROTECTION)
        .assert_false();

    // 4. Break & Mute do not prevent Balmhook from triggering on ally spell cast; enemy Nullifier
    //    basic-dispels Balmhook Protection.
    s.hero(omni).refresh_hero(true, true);
    s.hero(foe).control(omni, ControlKind::Break, 3.s());
    s.hero(foe).control(omni, ControlKind::Mute, 3.s());
    s.advance(100.ms());
    s.hero(omni).cast_on(Ab::PURIFICATION, ally).until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::BALMHOOK_PROTECTION)
        .assert_true();

    s.hero(foe)
        .use_item_on("item_nullifier", ally)
        .until_effect(ally, Ef::NULLIFIER_MUTE);
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::BALMHOOK_PROTECTION)
        .assert_false();
}

#[test]
fn balmhook_triggers_on_friendly_force_staff_and_allied_lane_creep() {
    let (mut s, [omni, ally, _foe]) = arena_passive([
        Seat::rad(Hero::OMNIKNIGHT)
            .level(1)
            .learn(Ab::PURIFICATION, 1)
            .item("item_force_staff")
            .neutral(3, "item_balmhook", None),
        Seat::rad(Hero::LINA).east(200),
        Seat::dire(Hero::LINA).east(1200),
    ]);
    let fcreep =
        s.spawn_demo_melee_creep(omni, Team::Radiant, dotaoss_testkit::arena_offset(0, 180));
    s.advance(100.ms());

    // Friendly-targeted item (Force Staff) on allied hero triggers Balmhook Protection.
    s.hero(omni)
        .use_item_on("item_force_staff", ally)
        .until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::BALMHOOK_PROTECTION)
        .assert_true();

    // Friendly-targeted spell (Purification) on allied lane creep also triggers Balmhook Protection.
    s.hero(omni).cast_on(Ab::PURIFICATION, fcreep).until_cast();
    s.advance(100.ms());
    s.observe(fcreep)
        .has_effect(Ef::BALMHOOK_PROTECTION)
        .assert_true();
}
