//! Comprehensive parity tests for Greater Horn of Battle (`item_horn_of_battle_greater`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Unbuyable / unsellable consumable (`AbilityCooldown = 30`, `mega_waves = 1`).
//! - `ITEM_FULLY_SHAREABLE`, `AllowedInBackpack = 1`, `ItemCanBeUsedWithoutInventory = 1`.
//! - Consumes on use, triggers team-wide 30s shared cooldown on allied copies, works under Silence,
//!   blocked by Mute.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Using Greater Horn of Battle works under Silence, consumes the horn, starts a team-wide 30s
/// cooldown on an ally's copy, and Mute blocks using it.
#[test]
fn horn_of_battle_greater_use_silence_team_shared_cd_and_mute() {
    let (mut s, [axe, ally, foe]) = arena_passive([
        Seat::rad(Hero::AXE).item("item_horn_of_battle_greater"),
        Seat::rad(Hero::LINA)
            .east(200)
            .item("item_horn_of_battle_greater"),
        Seat::dire(Hero::PUDGE).east(800),
    ]);

    // Silence does NOT block Greater Horn of Battle.
    s.hero(foe).control(axe, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(axe).silenced.assert_true();
    s.hero(axe)
        .use_item("item_horn_of_battle_greater")
        .until_cast();
    s.observe(axe)
        .item("item_horn_of_battle_greater")
        .has
        .assert_false();

    // Ally's copy enters the 30s team-wide shared cooldown.
    s.observe(ally)
        .item("item_horn_of_battle_greater")
        .cooldown
        .assert_in(Interval::data(
            "Team-wide 30s shared cooldown on ally's Greater Horn read on the cast tick (live 0.1s steps in float32, +-0.01)",
            29.89.s()..=30.01.s(),
        ));

    // Wait for cooldown to finish, then verify Mute blocks use.
    s.advance(30.5.s());
    s.observe(ally)
        .item("item_horn_of_battle_greater")
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
    s.hero(foe).control(ally, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.hero(ally)
        .try_use_item("item_horn_of_battle_greater")
        .expect_any_rejected();
}

/// Greater Horn of Battle is `ITEM_FULLY_SHAREABLE` (giving it to an ally allows the ally to use
/// it) and usable directly from the backpack (`ItemCanBeUsedWithoutInventory = 1`).
/// Uses Dire heroes so Radiant's team-wide 30s cooldown never bleeds across batch-15 cases.
#[test]
fn horn_of_battle_greater_fully_shareable_and_backpack_usable() {
    let (mut s, [_rad, axe, ally]) = arena_passive([
        Seat::rad(Hero::PUDGE).east(800),
        Seat::dire(Hero::AXE).item("item_horn_of_battle_greater"),
        Seat::dire(Hero::LINA).east(100),
    ]);

    // Give Greater Horn to ally -> ally receives it and can move it to backpack & use it!
    s.hero(axe).put_item("item_horn_of_battle_greater", ally);
    s.advance(600.ms());
    s.observe(axe)
        .item("item_horn_of_battle_greater")
        .has
        .assert_false();
    s.observe(ally)
        .item("item_horn_of_battle_greater")
        .has
        .assert_true();

    // Move to backpack and use immediately (no backpack mute / usable from backpack).
    s.hero(ally).backpack("item_horn_of_battle_greater", 0);
    s.advance(100.ms());
    s.hero(ally)
        .use_item("item_horn_of_battle_greater")
        .until_cast();
    s.observe(ally)
        .item("item_horn_of_battle_greater")
        .has
        .assert_false();
}

/// Ordering Greater Horn of Battle (`NO_TARGET | IMMEDIATE`, no `IGNORE_CHANNEL`) while channeling a
/// Town Portal Scroll: live Dota 7029 keeps the TP channel and defers the order until the TP lands
/// (no team-wide cooldown at `+0.1s`, the hero lands beside its fountain, then the horn is used
/// right after landing). Dire seats keep the deferred team-wide cooldown away from the Radiant
/// cases above in batch runs; the case first waits out a Dire cooldown an earlier batch case may
/// have left.
#[test]
fn horn_of_battle_greater_ordered_mid_tp_scroll_is_deferred_until_the_tp_lands() {
    let (mut s, [_rad, axe, ally]) = arena_passive([
        Seat::rad(Hero::PUDGE).east(800),
        Seat::dire(Hero::AXE).items([
            "item_horn_of_battle_greater",
            "item_horn_of_battle_greater",
            "item_tpscroll",
        ]),
        Seat::dire(Hero::LINA)
            .east(100)
            .item("item_horn_of_battle_greater"),
    ]);
    s.advance(31.s());

    // Control (equal in both engines): the first horn ordered outside a channel starts the team-wide
    // 30s cooldown on the ally's copy.
    s.hero(axe)
        .use_item("item_horn_of_battle_greater")
        .until_cast();
    s.observe(ally)
        .item("item_horn_of_battle_greater")
        .cooldown
        .assert_in(Interval::data(
            "Team-wide 30s shared cooldown read on the cast tick (live 0.1s steps in float32, +-0.01)",
            29.89.s()..=30.01.s(),
        ));
    s.advance(30.5.s());

    s.hero(axe).refresh_hero(true, true);
    let home = s.fountain_pos(Team::Dire);
    s.hero(axe).use_item_on("item_tpscroll", home);
    s.advance(1.s());
    s.hero(axe).use_item("item_horn_of_battle_greater");
    s.advance(100.ms());
    s.observe(ally)
        .item("item_horn_of_battle_greater")
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
    s.advance(2.5.s());
    s.observe(axe).pos.assert_within(
        home,
        Interval::data(
            "TP Scroll landed beside the Dire fountain (not back at the arena)",
            fixed!(0)..=fixed!(1200),
        ),
    );
    s.observe(ally)
        .item("item_horn_of_battle_greater")
        .cooldown
        .assert_in(Interval::data(
            "Deferred horn use right after the TP lands, 3.1-3.2s after the TP order: 30s team CD read at \
             +2.6s (live 29.5 or 29.6 in 0.1s float32 steps, +-0.01; dotaoss the exact 29.467)",
            29.46.s()..=29.61.s(),
        ));
}

#[test]
fn horn_of_battle_greater_octarine_does_not_reduce_team_shared_cd_and_not_cloned_by_double() {
    // Live Dota 7.42a (build 7029): Octarine Core on the Horn user does NOT reduce the 30.0s
    // team-wide shared cooldown applied to an ally's copy (reads ~29.8s, not 22.5s), and Arc
    // Warden's Tempest Double does NOT clone Greater Horn of Battle.
    let (mut s, [arc, ally, _]) = arena_passive([
        Seat::rad(Hero::ARC_WARDEN)
            .level(18)
            .learn(Ab::TEMPEST_DOUBLE, 3)
            .item("item_octarine_core")
            .item("item_quarterstaff")
            .item("item_horn_of_battle_greater"),
        Seat::rad(Hero::SVEN)
            .east(200)
            .item("item_horn_of_battle_greater"),
        sven_at(900),
    ]);

    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    s.advance(300.ms());
    let dbl = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.observe(dbl).item("item_quarterstaff").has.assert_true();
    s.observe(dbl)
        .item("item_horn_of_battle_greater")
        .has
        .assert_false();

    s.hero(arc)
        .use_item("item_horn_of_battle_greater")
        .until_cast();
    s.advance(200.ms());
    s.observe(ally)
        .item("item_horn_of_battle_greater")
        .cooldown
        .assert_in(Interval::data(
            "30s team CD unaffected by user's Octarine Core (~29.8s)",
            29.2.s()..=30.0.s(),
        ));
}
