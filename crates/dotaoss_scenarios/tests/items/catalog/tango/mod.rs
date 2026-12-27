//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Tango (`item_tango`) and
//! Tango (Shared) (`item_tango_single`).
//!
//! Note: tree-eating uses `DOTA_UNIT_ORDER_CAST_TARGET_TREE`, which `dotaoss_testkit`'s
//! `OrderIr::UseItemPoint` does not yet emit (only `OrderIr::CastPoint` converts to
//! `CAST_TARGET_TREE`). Tree-eating, planted-branch 2x duration, Salve coexistence, and shop
//! stock tests live in `legacy_non_vscript.rs`; ally sharing, charges, 40s shared-Tango expiry,
//! stack consumption, and Silence vs Mute are oracle-verified here against live Dota 7029.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer};

#[test]
fn tango_initial_charges_ally_sharing_consumption_and_40s_shared_expiry() {
    // Tango (`item_tango`, cost 90): 3 initial charges.
    // Casting on an allied hero spends 1 charge and gives the ally `item_tango_single` (1 charge,
    // expires after `duration_to_use = 40.0s`). Spending the 3rd charge consumes `item_tango`.
    let (mut s, [lion, ally1, ally2]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_tango"),
        Seat::rad(HeroId::LION).level(1).east(120),
        Seat::rad(HeroId::LION).level(1).east(240),
    ])
    .passive()
    .build();

    s.observe(lion).item("item_tango").has.assert_true();
    s.observe(lion).item("item_tango").charges.assert_eq(3);

    // Share 1st charge to ally1 -> Lion has 2 charges, ally1 receives `item_tango_single`.
    s.hero(lion).use_item_on("item_tango", ally1);
    s.advance(300.ms());
    s.observe(lion).item("item_tango").charges.assert_eq(2);
    s.observe(ally1).item("item_tango_single").has.assert_true();
    s.observe(ally1)
        .item("item_tango_single")
        .charges
        .assert_eq(1);

    // Share 2nd and 3rd charges to ally2 -> Lion's Tango is consumed at 0 charges.
    s.hero(lion).use_item_on("item_tango", ally2);
    s.advance(300.ms());
    s.observe(lion).item("item_tango").charges.assert_eq(1);
    s.hero(lion).use_item_on("item_tango", ally2);
    s.advance(300.ms());
    s.observe(lion).item("item_tango").has.assert_false();

    // Shared Tango (`item_tango_single`) persists at 35s and expires after 40s (`duration_to_use = 40`).
    s.advance(35.s());
    s.observe(ally1).item("item_tango_single").has.assert_true();
    s.advance(6.s());
    s.observe(ally1)
        .item("item_tango_single")
        .has
        .assert_false();
}

#[test]
fn tango_silence_allows_mute_blocks_ally_share() {
    // Silenced hero CAN share a Tango onto an ally; Muted hero CANNOT share a Tango.
    let (mut s, [lion, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_tango"),
        Seat::rad(HeroId::LION).level(1).east(120),
    ])
    .passive()
    .build();

    // Silenced -> can share 1st charge.
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 2.s());
    s.hero(lion).use_item_on("item_tango", ally);
    s.advance(300.ms());
    s.observe(lion).item("item_tango").charges.assert_eq(2);
    s.observe(ally).item("item_tango_single").has.assert_true();

    // Muted -> sharing refused (hard-stopping rejection placed last).
    s.hero(lion).mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_tango", ally)
        .expect_any_rejected();
    s.observe(lion).item("item_tango").charges.assert_eq(2);
}
