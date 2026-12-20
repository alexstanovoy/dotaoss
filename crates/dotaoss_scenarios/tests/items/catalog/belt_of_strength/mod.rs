//! Comprehensive parity tests for Belt of Strength (`item_belt_of_strength`).
//!
//! Verified against live Dota 7.42a (`build 7029`): `+6 STR` (`+120` max HP, `+0.6` HP regen/s,
//! `+6` base damage on STR heroes, `+0` on AGI/INT heroes, `+0.45/stat` on Universal heroes),
//! duplicate stacking, backpack grace + 6s mute / drop / Break / Mute lifecycle, Manta illusion
//! inheritance, and Power Treads auto-combine.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Build 7029 `item_belt_of_strength`: `+6 STR` gives `+120` max HP to all heroes, `+6` base
/// attack damage to STR heroes (Pudge L1: `73 -> 79`), `+0` to AGI heroes (Anti-Mage L1: `56`),
/// and `floor((66+6)*0.45) - floor(66*0.45) = 32 - 29 = +3` to Universal heroes (Arc Warden
/// L1: `55 -> 58`). 2x Belt stacks additively (`+12 STR` -> `+240` HP, `+12` dmg on Pudge).
#[test]
fn belt_of_strength_stats_across_primary_attributes_and_duplicate_stacking() {
    let (mut s, [pudge, am, aw]) = arena_passive([
        Seat::rad(Hero::PUDGE),
        Seat::rad(Hero::ANTIMAGE).east(200),
        Seat::dire(Hero::ARC_WARDEN).east(400),
    ]);

    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);
    s.observe(am).max_hp.assert_eq(620);
    s.observe(am).attack_damage.assert_eq(56);
    s.observe(aw).max_hp.assert_eq(600);
    s.observe(aw).attack_damage.assert_eq(55);

    s.hero(pudge).item("item_belt_of_strength");
    s.hero(am).item("item_belt_of_strength");
    s.hero(aw).item("item_belt_of_strength");

    s.observe(pudge).max_hp.assert_eq(820);
    s.observe(pudge).attack_damage.assert_eq(79);
    s.observe(am).max_hp.assert_eq(740);
    s.observe(am).attack_damage.assert_eq(56);
    s.observe(aw).max_hp.assert_eq(720);
    s.observe(aw).attack_damage.assert_eq(58);

    // Duplicate stacking: 2nd Belt of Strength adds another +6 STR.
    s.hero(pudge).item("item_belt_of_strength");
    s.observe(pudge).max_hp.assert_eq(940);
    s.observe(pudge).attack_damage.assert_eq(85);
}

/// `+6 STR` adds `+0.6` HP regen/s (Pudge L1: `2.5 + 25*0.1 = 5.0/s` bare vs `5.6/s` with Belt
/// of Strength), measured across a 3-beat regen timeline against an unequipped control.
#[test]
fn belt_of_strength_hp_regen_timeline() {
    let (mut s, [with_belt, bare]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_belt_of_strength"),
        Seat::dire(Hero::PUDGE).east(500),
    ]);
    s.hero(with_belt).set_vitals(Some(200), None);
    s.hero(bare).set_vitals(Some(200), None);

    // Beat 1 at 5s: bare +25 -> 225, belt +28 -> 228.
    s.advance(5.s());
    s.observe(bare)
        .hp
        .assert_in(Interval::data("5s bare Pudge regen (5.0/s)", 224..=226));
    s.observe(with_belt)
        .hp
        .assert_in(Interval::data("5s Belt Pudge regen (5.6/s)", 227..=229));

    // Beat 2 at 10s: bare +50 -> 250, belt +56 -> 256.
    s.advance(5.s());
    s.observe(bare)
        .hp
        .assert_in(Interval::data("10s bare Pudge regen (5.0/s)", 249..=251));
    s.observe(with_belt)
        .hp
        .assert_in(Interval::data("10s Belt Pudge regen (5.6/s)", 255..=257));

    // Beat 3 at 15s: bare +75 -> 275, belt +84 -> 284.
    s.advance(5.s());
    s.observe(bare)
        .hp
        .assert_in(Interval::data("15s bare Pudge regen (5.0/s)", 274..=276));
    s.observe(with_belt)
        .hp
        .assert_in(Interval::data("15s Belt Pudge regen (5.6/s)", 283..=285));
}

/// Backpack immediately removes Belt of Strength stats, moving back after the 5s backpack grace
/// window incurs the 6s backpack mute CD before restoring stats, dropping removes stats
/// immediately, and neither Break nor Mute disables passive STR bonuses.
#[test]
fn belt_of_strength_backpack_drop_break_and_mute_lifecycle() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_belt_of_strength"),
        sven_at(500),
    );
    s.observe(pudge).max_hp.assert_eq(820);
    s.observe(pudge).attack_damage.assert_eq(79);

    // Break and Mute do not suppress passive item stats.
    s.hero(pudge).break_passives(3.s()).mute(3.s());
    s.advance(0.5.s());
    s.observe(pudge).broken.assert_true();
    s.observe(pudge).muted.assert_true();
    s.observe(pudge).max_hp.assert_eq(820);
    s.observe(pudge).attack_damage.assert_eq(79);
    s.advance(3.s());

    // Move to backpack: stats drop immediately; stay past 5s grace window so unbackpack mutes 6s.
    s.hero(pudge).backpack("item_belt_of_strength", 0);
    s.advance(0.2.s());
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);
    s.advance(5.5.s());

    // Return to active slot: muted for 6s outside shop, then active again.
    s.hero(pudge).unbackpack("item_belt_of_strength", 0);
    s.advance(5.s());
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);
    s.advance(1.5.s());
    s.observe(pudge).max_hp.assert_eq(820);
    s.observe(pudge).attack_damage.assert_eq(79);

    // Drop adjacent: item leaves inventory and stats revert immediately.
    s.hero(pudge).drop_item("item_belt_of_strength", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge)
        .item("item_belt_of_strength")
        .has
        .assert_false();
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);
}

/// Manta illusions inherit `+6 STR` from Belt of Strength (both max HP and STR primary base
/// attack damage).
#[test]
fn belt_of_strength_manta_illusion_inherits_strength() {
    let (mut s, [with_belt, control]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_manta")
            .item("item_belt_of_strength"),
        Seat::dire(Hero::PUDGE).east(1200).item("item_manta"),
    ]);

    s.hero(with_belt).use_item("item_manta").until_completed();
    s.hero(control).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill_belt = s.illusion(with_belt, 0);
    let ill_ctrl = s.illusion(control, 0);

    // Pudge + Manta (+10 STR): 900 HP, avg base dmg 83. Plus Belt (+6 STR): 1020 HP, dmg 89.
    s.observe(ill_ctrl).max_hp.assert_eq(900);
    s.observe(ill_ctrl).attack_damage.assert_eq(83);
    s.observe(ill_belt).max_hp.assert_eq(1020);
    s.observe(ill_belt).attack_damage.assert_eq(89);
}

/// Belt of Strength auto-combines with Boots of Speed + Gloves of Haste into STR Power Treads.
#[test]
fn belt_of_strength_auto_combines_into_strength_power_treads() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE)
            .item("item_boots")
            .item("item_gloves"),
        sven_at(500),
    );
    s.observe(pudge)
        .item("item_power_treads")
        .has
        .assert_false();

    s.hero(pudge).item("item_belt_of_strength");
    s.advance(0.1.s());
    s.observe(pudge).item("item_power_treads").has.assert_true();
    s.observe(pudge)
        .item("item_belt_of_strength")
        .has
        .assert_false();
    // Power Treads (STR): +10 STR (+200 HP -> 900), +55 melee MS (280 -> 335).
    s.observe(pudge).max_hp.assert_eq(900);
    s.observe(pudge).move_speed.assert_eq(fixed!(335));
}
