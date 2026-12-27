//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Manic (`item_enhancement_manic`, Tier 4 neutral enchantment).
//!
//! Build 7029 KV: `ItemIsNeutralPassiveDrop = 1`, `MaxLevel = 1`, `ItemPurchasable = 0`,
//! `ItemSellable = 0`, `bat_reduce = 18` (`-18%` BAT -> `BAT * 0.82`), `cast_speed = 20`
//! (`-20%` linear cast time), `vision_reduce = 20` (`-20%` vision range).

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, fixed, item};

/// Manic reduces cast time linearly by `20%` (Nature's Prophet `Teleportation` `3.0s -> 2.4s`:
/// still at `ARENA_WEST` at `2.1s`, already teleported at `2.65s`, whereas baseline without Manic
/// is still casting at `2.65s`), reduces BAT by `18%` (increasing attack cadence over a 10s
/// volley), and is unaffected by Break or Mute.
#[test]
fn enhancement_manic_linear_cast_time_20pct_bat_18pct_cadence_and_ignores_break() {
    // 1. Linear cast-time reduction: Furion Teleportation has 3.0s cast point.
    // With Manic (-20% linear): 3.0 * 0.80 = 2.40s -> arrives at east(600) BEFORE 2.65s!
    // Without Manic (baseline): 3.00s -> STILL at ARENA_WEST at 2.65s!
    let (mut s, [furion_manic, furion_base, target]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(6)
            .learn(Ab::TELEPORTATION, 1)
            .neutral(
                4,
                "item_minotaur_horn",
                Some(item("item_enhancement_manic")),
            ),
        Seat::rad(HeroId::FURION)
            .east(-200)
            .level(6)
            .learn(Ab::TELEPORTATION, 1)
            .neutral(
                4,
                "item_minotaur_horn",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::LINA)
            .east(1200)
            .item("item_heart")
            .item("item_heart")
            .item("item_platemail"),
    ])
    .passive()
    .build();

    // Break + Mute do NOT disable Manic's cast-time reduction!
    s.hero(furion_manic)
        .control(furion_manic, ControlKind::Break, 4.s())
        .mute(4.s());
    s.advance(100.ms());
    s.observe(furion_manic).broken.assert_true();

    let dest_manic = arena_east(400);
    let dest_base = arena_east(600);
    s.hero(furion_manic).cast_on(Ab::TELEPORTATION, dest_manic);
    s.hero(furion_base).cast_on(Ab::TELEPORTATION, dest_base);

    // At +2.1s: NEITHER has finished casting yet.
    s.advance(2.1.s());
    s.observe(furion_manic).pos.assert_within(
        arena_east(0),
        Interval::data(
            "Manic Furion still casting at 2.1s (< 2.4s)",
            fixed!(0)..=fixed!(20),
        ),
    );
    s.observe(furion_base).pos.assert_within(
        arena_east(-200),
        Interval::data(
            "Baseline Furion still casting at 2.1s (< 3.0s)",
            fixed!(0)..=fixed!(20),
        ),
    );

    // At +2.7s (past 2.4s linear, before 3.0s baseline): Manic Furion arrived, baseline still casting!
    s.advance(600.ms());
    s.observe(furion_manic).pos.assert_within(
        dest_manic,
        Interval::data(
            "Manic -20% linear cast time completes Teleportation by 2.7s (2.4s)",
            fixed!(0)..=fixed!(20),
        ),
    );
    s.observe(furion_base).pos.assert_within(
        arena_east(-200),
        Interval::data(
            "Baseline Furion still casting at 2.7s (< 3.0s)",
            fixed!(0)..=fixed!(20),
        ),
    );

    // At +3.3s: baseline Furion also arrives.
    s.advance(600.ms());
    s.observe(furion_base).pos.assert_within(
        dest_base,
        Interval::data(
            "Baseline Furion completes Teleportation by 3.3s (3.0s)",
            fixed!(0)..=fixed!(20),
        ),
    );

    // 2. -18% BAT attack cadence speedup: L6 Furion (BAT 1.5 -> with Manic 1.5 * 0.82 = 1.23s).
    // Give Manic Furion 1x Hyperstone (+60 AS) -> attacks target over 9.0s from first landed hit!
    s.hero(furion_manic)
        .at(arena_east(900))
        .item("item_hyperstone");
    s.advance(100.ms());
    s.hero(furion_manic).attack(target).until_hit();
    let m_atk = s.checkpoint();
    s.advance(9.s());
    s.hero(furion_manic).hold();
    // L6 Furion AGI = 22 + 5*3.4 = 39 -> total AS = 139 + 60 = 199.
    // Attack interval with Manic (-18% BAT -> 1.23): 1.23 / 1.99 = 0.618s -> ~14-15 hits in 9.0s!
    // (Without Manic: 1.5 / 1.99 = 0.754s -> only 11-12 hits in 9.0s!)
    // L6 Furion avg dmg ~65 on target armor (3.5 + 10 Platemail = 13.5 -> mult 0.5525) = ~36 dmg/hit!
    // 14-15 hits * 36 = ~504..540 (baseline 11-12 hits * 36 = ~396..432 — cleanly separated!).
    s.observe_damage_since(m_atk, target)
        .by_attack()
        .assert_in(Interval::data(
            "Manic -18% BAT 9s volley (~14-15 hits * ~35-38 dmg = 490..=590)",
            475..=610,
        ));
}

/// Live Dota 7029: Manic's `-20%` cast time reduction stacks additively with Yasha and Kaya's
/// `+25%` cast speed (`20%` reduction) for `40%` total reduction on Furion Teleportation
/// (`3.0 s -> 1.80 s`: still casting at `1.65 s`, arrived at `1.88 s`, vs `2.40 s` for either alone).
#[test]
fn enhancement_manic_with_yasha_and_kaya_cast_speed_timing() {
    let (mut s, [furion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(6)
            .learn(Ab::TELEPORTATION, 1)
            .item("item_yasha_and_kaya")
            .neutral(
                4,
                "item_minotaur_horn",
                Some(item("item_enhancement_manic")),
            ),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .passive()
    .build();
    let dest = arena_east(400);
    s.hero(furion).cast_on(Ab::TELEPORTATION, dest);
    s.advance(1.65.s());
    s.observe(furion).pos.assert_within(
        arena_east(0),
        Interval::data("Still casting at 1.65 s (< 1.80 s)", fixed!(0)..=fixed!(20)),
    );
    s.advance(0.25.s());
    s.observe(furion).pos.assert_within(
        dest,
        Interval::data(
            "Arrived by 1.90 s (> 1.80 s additive, < 2.40 s single)",
            fixed!(0)..=fixed!(20),
        ),
    );
}
