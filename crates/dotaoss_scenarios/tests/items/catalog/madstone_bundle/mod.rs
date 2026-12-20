//! Comprehensive parity tests for Madstone Bundle (`item_madstone_bundle`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Unbuyable / unsellable neutral-camp drop (`ItemCastOnPickup = 1`, `AutoPickup = 1`,
//!   `ItemKillable = 0`, `die_time = 20`, `madstone_primary = 2 3 4`, `madstone_secondary = 1 2 3`).
//! - Most Madstone Bundle mechanics (contested neutral camp drop, auto-pickup loot, Madstone
//!   currency counter, 20s ground expiration) require neutral-camp & economy queries outside
//!   `dotaoss_testkit`'s VScript exporter and live in `legacy_non_vscript.rs`.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;

/// Live Dota 7029: `ItemCastOnPickup = 1` consumes `item_madstone_bundle` immediately when
/// received into inventory (`has_item == false`). `dotaoss` leaves the bundle sitting in an
/// active inventory slot (`has_item == true`) when received directly.
#[test]
#[ignore = "pv3 RED: item_madstone_bundle lacks ItemCastOnPickup on inventory receive (live 7029 has_item=false, dotaoss SOFT=true)"]
fn madstone_bundle_cast_on_pickup_does_not_occupy_inventory() {
    let (mut s, [axe, _foe]) = duel(Seat::rad(Hero::AXE), Seat::dire(Hero::LINA).east(600));
    // Control (passes in both engines): hero is alive and starts without the bundle.
    s.observe(axe).alive.assert_true();
    s.observe(axe)
        .item("item_madstone_bundle")
        .has
        .assert_false();

    s.hero(axe).item("item_madstone_bundle");
    s.advance(200.ms());
    s.observe(axe)
        .item("item_madstone_bundle")
        .has
        .assert_false();
}
