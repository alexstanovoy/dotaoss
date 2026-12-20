//! Comprehensive parity tests for Red Ledger (`item_red_ledger`, Tier 1 neutral).
//!
//! Verified against live Dota 7.42a (`build 7029`): `120.0s` CD (`96.0s` Octarine), `IMMEDIATE |
//! NO_TARGET | DONT_PROC_OTHER_ABILITIES` (`0` Magic Stick charges), Mute/Stun block while
//! Silence/Root allow, mid-TP Scroll channel behavior, and exact hit-list marking / kill+assist
//! gold / auto-renewal / Dormant Curio scaling / Tier 1 Madstone crafting in `legacy_non_vscript`.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Casting Red Ledger enters `120.0s` CD (`96.0s` with Octarine Core), grants `0` Magic Stick
/// charges (`DONT_PROC_OTHER_ABILITIES`), is blocked by Mute and Stun (`CD == 0`), and is allowed
/// under Silence + Root.
#[test]
fn red_ledger_cooldown_octarine_no_magic_stick_and_controls() {
    let (mut s, [bearer, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).neutral(1, "item_red_ledger", None),
        Seat::dire(Hero::SVEN).east(300).item("item_magic_stick"),
    ]);

    // 1. Cast enters 120.0s CD and grants 0 Magic Stick charges to nearby enemy.
    s.hero(bearer).use_item("item_red_ledger").until_cast();
    s.advance(0.1.s());
    s.observe(bearer)
        .item("item_red_ledger")
        .cooldown
        .assert_in(Interval::data(
            "Red Ledger 120.0s CD",
            119.5.s()..=120.0.s(),
        ));
    s.observe(foe).item("item_magic_stick").charges.assert_eq(0);

    // 2. Octarine Core (20% CDR) reduces Red Ledger CD 120.0s -> 96.0s.
    s.hero(bearer)
        .refresh_hero(true, true)
        .item("item_octarine_core");
    s.advance(0.1.s());
    s.hero(bearer).use_item("item_red_ledger").until_cast();
    s.observe(bearer)
        .item("item_red_ledger")
        .cooldown
        .assert_in(Interval::data(
            "120.0s * 0.8 Octarine CDR = 96.0s",
            95.5.s()..=96.05.s(),
        ));

    // 3. Mute & Stun block Red Ledger; Silence + Root allow it.
    s.hero(bearer).refresh_hero(true, true).mute(2.s());
    s.advance(0.1.s());
    s.hero(bearer)
        .try_use_item("item_red_ledger")
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(bearer)
        .item("item_red_ledger")
        .cooldown
        .assert_eq(0.s());
    s.advance(2.1.s());

    s.hero(bearer).stun_self(2.s());
    s.advance(0.1.s());
    s.hero(bearer)
        .try_use_item("item_red_ledger")
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(bearer)
        .item("item_red_ledger")
        .cooldown
        .assert_eq(0.s());
    // Live Dota 7029 holds an order given under a stun and casts it as the stun ends (pinned by
    // `black_king_bar_ordered_while_stunned_activates_when_stun_ends`): stop it, so the cast below
    // under Silence + Root is the one measured.
    s.hero(bearer).stop();
    s.advance(2.1.s());

    s.hero(bearer)
        .control(bearer, dotaoss_proto::ControlKind::Silence, 2.s())
        .root_self(2.s());
    s.advance(0.1.s());
    s.hero(bearer)
        .try_use_item("item_red_ledger")
        .allow_rejected();
    s.advance(0.15.s());
    s.observe(bearer)
        .item("item_red_ledger")
        .cooldown
        .assert_in(Interval::data(
            "cast under Silence+Root: 96s",
            95.3.s()..=96.05.s(),
        ));
}

/// Red Ledger (`IMMEDIATE`, no `IGNORE_CHANNEL`) ordered mid-TP Scroll channel: in live Dota 7.42a
/// (`build 7029`), Red Ledger is deferred during TP (`CD == 0s` mid-TP) and TP completes to
/// Radiant fountain, whereas `dotaoss` fires it immediately (`CD = 119.8s`) and cancels TP.
/// Control: Phase Boots (`IGNORE_CHANNEL`) ordered mid-TP keep the channel in both engines.
#[test]
#[ignore = "pv3 RED: ordering Red Ledger mid-TP Scroll casts it at once and cancels the TP in dotaoss (mid-TP item_cd=119.8s, outside ARENA_WEST=false) vs deferred while the TP channels in Dota 7029 (act item_cd=0, landed act=true); Phase Boots control keeps the TP in both"]
fn red_ledger_mid_tp_scroll_channel() {
    let (mut s, [bearer, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_tpscroll")
            .neutral(1, "item_red_ledger", None),
        sven_at(500),
    ]);
    super::phase_boots_keep_tp_channel(&mut s, bearer);

    let home = s.fountain_pos(Team::Radiant);
    s.hero(bearer).use_item_on("item_tpscroll", home);
    s.advance(0.6.s());
    s.hero(bearer)
        .try_use_item("item_red_ledger")
        .allow_rejected();
    s.advance(0.2.s());
    // Mid-TP: Red Ledger deferred (CD == 0 while TP channels).
    s.observe(bearer)
        .item("item_red_ledger")
        .cooldown
        .assert_eq(0.s());
    s.advance(3.2.s());

    // Post-TP: TP completed to Radiant fountain.
    s.observe(bearer)
        .pos
        .assert_outside(ARENA_WEST, fixed!(1000));
}
