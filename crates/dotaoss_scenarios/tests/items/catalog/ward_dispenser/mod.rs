//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Observer and Sentry Wards (`item_ward_dispenser` + `item_recipe_ward_dispenser`).
//!
//! Build 7029 KV: `ItemPurchasable = 0`, `ItemDisassembleRule = NEVER`, `AbilityCastRange = 500`,
//! `AbilityCooldown = 0`, `ItemShareability = ITEM_FULLY_SHAREABLE`, `IsTempestDoubleClonable = 0`.
//! Auto-combines `item_ward_observer + item_ward_sentry` (and merges extra observer/sentry charges);
//! planting the last observer reverts to `item_ward_sentry`.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

/// Observer + Sentry auto-combines into Ward Dispenser; extra wards merge in; planting the last
/// Observer reverts the stack to `item_ward_sentry`; ally unit-target transfers 1 Observer;
/// Mute blocks planting while Silence allows it.
#[test]
fn ward_dispenser_auto_combine_plant_revert_ally_transfer_mute_and_silence() {
    let (mut s, [hero, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS),
        Seat::rad(HeroId::SVEN).east(250),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    // Grant Observer + Sentry after build so both engines execute the auto-combine live (1 obs + 1 sentry).
    s.hero(hero)
        .item("item_ward_observer")
        .item("item_ward_sentry");
    s.advance(100.ms());

    // Auto-combined into Ward Dispenser (1 observer primary charge).
    s.observe(hero)
        .item("item_ward_dispenser")
        .has
        .assert_true();
    s.observe(hero)
        .item("item_ward_observer")
        .has
        .assert_false();
    s.observe(hero).item("item_ward_sentry").has.assert_false();

    // Adding a 2nd Observer Ward merges into the existing Ward Dispenser (2 observer charges).
    s.hero(hero).item("item_ward_observer");
    s.advance(100.ms());
    s.observe(hero)
        .item("item_ward_observer")
        .has
        .assert_false();
    s.observe(hero)
        .item("item_ward_dispenser")
        .charges
        .assert_eq(2);

    // Mute blocks planting from Ward Dispenser.
    s.hero(hero).mute(2.s());
    s.advance(100.ms());
    s.hero(hero)
        .try_use_item_on("item_ward_dispenser", arena_east(150))
        .allow_rejected();
    s.advance(100.ms());
    s.observe(hero)
        .item("item_ward_dispenser")
        .charges
        .assert_eq(2);

    // Silence does NOT block planting: planting 1 Observer drops charges 2 -> 1 (still dispenser!).
    s.advance(2.1.s());
    s.hero(hero).control(hero, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(hero).silenced.assert_true();
    s.hero(hero)
        .use_item_on("item_ward_dispenser", arena_east(150))
        .until_cast();
    s.observe(hero)
        .item("item_ward_dispenser")
        .has
        .assert_true();
    s.observe(hero)
        .item("item_ward_dispenser")
        .charges
        .assert_eq(1);

    // Unit-target ally transfers the last Observer Ward -> hero reverts to Sentry Ward, ally gains Observer!
    s.advance(1.2.s());
    s.hero(hero).use_item_on("item_ward_dispenser", ally);
    s.advance(400.ms());
    s.observe(hero)
        .item("item_ward_dispenser")
        .has
        .assert_false();
    s.observe(hero).item("item_ward_sentry").has.assert_true();
    s.observe(ally).item("item_ward_observer").has.assert_true();

    // Re-combine into Ward Dispenser and plant the last Observer -> reverts to Sentry Ward!
    s.hero(hero).item("item_ward_observer");
    s.advance(100.ms());
    s.observe(hero)
        .item("item_ward_dispenser")
        .has
        .assert_true();
    s.hero(hero)
        .use_item_on("item_ward_dispenser", arena_east(220))
        .until_cast();
    s.observe(hero)
        .item("item_ward_dispenser")
        .has
        .assert_false();
    s.observe(hero).item("item_ward_sentry").has.assert_true();

    // Re-combine and drop at ARENA_WEST.
    s.hero(hero).item("item_ward_observer");
    s.advance(100.ms());
    s.hero(hero).drop_item("item_ward_dispenser", ARENA_WEST);
    s.advance(200.ms());
    s.observe(hero)
        .item("item_ward_dispenser")
        .has
        .assert_false();
}

/// Tempest Double does not copy Observer and Sentry Wards (`IsTempestDoubleClonable = 0`), though it copies the
/// Ogre Axe beside it.
#[test]
fn ward_dispenser_is_not_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_ward_dispenser", false);
}
