//! Comprehensive parity tests for Minotaur Horn (`item_minotaur_horn`, Tier 4 Neutral Artifact).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Tier 4 Neutral Artifact (unpurchasable, unsellable, 14 Madstone at 50:00+).
//! - Active (`40.0s` CD, `0` mana, `3.0s` duration; Dormant Curio boosts duration `+30%` to `3.9s`,
//!   tested in `legacy_non_vscript.rs`):
//!   - Grants `debuff_immune = true` and `+60%` magic resistance.
//!   - Applies basic self-dispel on cast (removes Silence).
//!   - Blocks incoming non-piercing stuns (e.g. Sven Storm Hammer) while active.
//!   - Allowed under Silence, blocked by Mute.
//! - Note: `dotaoss` reuses BKB's `modifier_black_king_bar_immune` key while live Dota 7029 uses
//!   `"modifier_minotaur_horn_immune"`; tests assert `debuff_immune`, statuses, and damage directly.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Active Minotaur Horn (`40s` CD, `3.0s` duration) self-dispels Silence, grants `debuff_immune`
/// and `+60%` magic resistance (Zeus Arc Lightning reduced by 60%), blocks incoming Sven Storm
/// Hammer stun, persists mid-duration (`t=1.5s`), expires after `3.0s`, and is blocked by Mute.
#[test]
fn minotaur_horn_debuff_immunity_magic_resist_dispel_stun_block_and_mute() {
    // Lina L1: MR 28.5% -> with Minotaur Horn +60% MR: 1 - 0.715*0.40 = 71.4% MR (factor 0.286).
    // Zeus Arc Lightning L1 = 105 magic dmg:
    //   bare = 105 * 0.715 = 75.1; under Minotaur Horn = 105 * 0.286 = 30.0 (28..=33)!
    let (mut s, [lina, zeus, sven]) = arena_passive([
        Seat::rad(Hero::LINA).neutral(4, "item_minotaur_horn", None),
        Seat::dire(Hero::ZEUS)
            .east(350)
            .level(1)
            .learn(Ab::ARC_LIGHTNING, 1),
        Seat::dire(Hero::SVEN)
            .offset(350, 180)
            .level(1)
            .learn(Ab::STORM_BOLT, 1),
    ]);

    // 1. Enemy Silences Lina -> Minotaur Horn is usable under Silence AND basic-dispels Silence!
    s.hero(zeus).control(lina, ControlKind::Silence, 5.s());
    s.advance(100.ms());
    s.observe(lina).silenced.assert_true();
    s.hero(lina).use_neutral().until_cast();
    s.advance(100.ms());

    s.observe(lina).silenced.assert_false();
    s.observe(lina).debuff_immune.assert_true();
    s.observe(lina)
        .item("item_minotaur_horn")
        .cooldown
        .assert_in(Interval::data(
            "Minotaur Horn 40s CD read 0.1s after the cast (live 0.1s steps in float32, +-0.01)",
            39.89.s()..=40.01.s(),
        ));

    // 2. +60% magic resistance on incoming Zeus Arc Lightning (105 * 0.286 = 30.0, NOT 75!)
    //    AND incoming Sven Storm Bolt does NOT stun Lina while debuff_immune!
    let m_arc = s.checkpoint();
    s.hero(zeus)
        .cast_on(Ab::ARC_LIGHTNING, lina)
        .until_hit_on(lina);
    s.advance(100.ms());
    s.observe_damage_since(m_arc, lina)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data(
            "Arc Lightning reduced by Minotaur Horn +60% MR (105 * 0.286 = 30.0)",
            28..=33,
        ));

    s.hero(sven)
        .cast_on(Ab::STORM_BOLT, lina)
        .until_hit_on(lina);
    s.advance(100.ms());
    s.observe(lina).stunned.assert_false();

    // 3. Duration timeline: still debuff_immune mid-duration (~1.5s), expired past 3.0s (~3.3s)!
    s.advance(0.7.s());
    s.observe(lina).debuff_immune.assert_true();
    s.advance(1.8.s());
    s.observe(lina).debuff_immune.assert_false();

    // 4. Mute blocks Minotaur Horn.
    s.hero(lina).refresh_hero(true, true);
    s.hero(zeus).control(lina, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.hero(lina)
        .try_use_item("item_minotaur_horn")
        .expect_any_rejected();
}

/// Ordering Minotaur Horn (`IMMEDIATE | NO_TARGET`, no `IGNORE_CHANNEL`) while channeling a Town
/// Portal Scroll: live Dota 7029 keeps the TP channel and defers the order until the TP lands
/// (Minotaur Horn stays off cooldown and grants no debuff immunity at `+0.1s`, the hero lands
/// beside the Radiant fountain, then Minotaur Horn is cast right after landing).
#[test]
fn minotaur_horn_ordered_mid_tp_scroll_is_deferred_until_the_tp_lands() {
    let (mut s, [axe, _foe]) = duel(
        Seat::rad(Hero::AXE)
            .item("item_tpscroll")
            .neutral(4, "item_minotaur_horn", None),
        Seat::dire(Hero::LINA).east(800),
    );
    // Control (equal in both engines): ordered outside a channel it starts its 40s cooldown.
    s.hero(axe).use_neutral().until_cast();
    s.observe(axe)
        .item("item_minotaur_horn")
        .cooldown
        .assert_in(Interval::data(
            "Minotaur Horn 40s CD read on the cast tick (live 0.1s steps in float32, +-0.01)",
            39.89.s()..=40.01.s(),
        ));

    s.advance(3.2.s());
    s.hero(axe).refresh_hero(true, true);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(axe).use_item_on("item_tpscroll", home);
    s.advance(1.s());
    s.hero(axe).use_neutral();
    s.advance(100.ms());
    s.observe(axe)
        .item("item_minotaur_horn")
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
    s.advance(2.5.s());
    s.observe(axe).pos.assert_within(
        home,
        Interval::data(
            "TP Scroll landed beside the Radiant fountain (not at the arena 11806u away)",
            fixed!(0)..=fixed!(1200),
        ),
    );
    s.observe(axe)
        .item("item_minotaur_horn")
        .cooldown
        .assert_in(Interval::data(
            "Deferred Minotaur Horn cast right after the TP lands, 3.1-3.2s after the TP order: 40s CD read at +2.6s \
             (live 39.5 or 39.6 in 0.1s float32 steps, +-0.01)",
            39.49.s()..=39.61.s(),
        ));
}

/// Activating Minotaur Horn (3s) immediately after Black King Bar (9s) keeps both debuff
/// immunities running independently (still debuff immune at t = 4.5s, NOT truncated to 3s) AND
/// stacks both +60% Magic Resistance buffs multiplicatively (~46 Dagon dmg vs ~114 under BKB alone).
#[test]
fn minotaur_horn_and_bkb_coexist_with_full_duration_and_stacking_mr() {
    let (mut s, [lina, zeus]) = arena_passive([
        Seat::rad(Hero::LINA)
            .item("item_black_king_bar")
            .neutral(4, "item_minotaur_horn", None),
        Seat::dire(Hero::ZEUS).east(350).level(1).item("item_dagon"),
    ]);

    // Control: under BKB alone (28.5% base + 60% BKB = 71.4% MR), Dagon 1 (400 Magical) deals ~114.
    s.hero(lina).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(zeus).use_item_on("item_dagon", lina).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, lina)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Control: Dagon 1 through BKB alone (~114)",
            110..=119,
        ));

    // Pop Minotaur Horn while BKB still has ~8.8s remaining:
    // 1. Both +60% MR buffs stack multiplicatively: 400 * 0.715 * 0.4 * 0.4 = 45.8 (~46)!
    s.hero(zeus).refresh_hero(true, true);
    s.hero(lina).set_pools(100, 100);
    s.hero(lina).use_neutral().until_cast();
    s.advance(100.ms());
    let m_both = s.checkpoint();
    s.hero(zeus).use_item_on("item_dagon", lina).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_both, lina)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Dagon 1 through BKB + Minotaur Horn stacked +60% MR (~46)",
            42..=50,
        ));

    // 2. Advance 4.0s (past Minotaur Horn's 3.0s duration, well inside BKB's 9.0s): still debuff immune!
    s.advance(4.0.s());
    s.observe(lina).debuff_immune.assert_true();
}
