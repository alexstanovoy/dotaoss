//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Smoke of Deceit
//! (`item_smoke_of_deceit`).
//!
//! Note (`dotaoss_testkit` gap): the VScript compiler spawns heroes via `CreateUnitByName`
//! without `SetAssignedHeroEntity`, so Dota 7.42a's `item_smoke_of_deceit` consumes the item
//! without applying `modifier_smoke_of_deceit` to unassigned hero entities. Activation,
//! backpack usability (`ItemCanBeUsedWithoutInventory = 1`), full shareability, and Silence vs
//! Mute are oracle-verified here; `modifier_smoke_of_deceit` speed, spread, break radius,
//! 50s duration, Gleipnir AoE scaling, and shop stock live in `legacy_non_vscript.rs`.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::{dire, duel};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, effect};

#[test]
fn smoke_of_deceit_usable_from_backpack_shareable_and_silence_vs_mute() {
    // 1. `ItemCanBeUsedWithoutInventory = 1`: Smoke CAN be activated directly from backpack!
    // 2. `ITEM_FULLY_SHAREABLE`: giving Smoke to an ally lets the ally activate it.
    // 3. Silenced hero CAN use Smoke; Muted hero CANNOT use Smoke (rejection placed last).
    let (mut s, [caster, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_smoke_of_deceit"),
        Seat::rad(HeroId::LION).level(1).east(100),
    ])
    .passive()
    .build();

    // 1. Backpack activation consumes Smoke immediately without moving it to active slots.
    s.hero(caster).backpack("item_smoke_of_deceit", 0);
    s.advance(100.ms());
    s.hero(caster).use_item("item_smoke_of_deceit").until_cast();
    s.observe(caster)
        .item("item_smoke_of_deceit")
        .has
        .assert_false();

    // 2. Fully shareable: give Smoke to ally -> ally holds and casts it.
    s.hero(caster).item("item_smoke_of_deceit").refresh();
    s.advance(100.ms());
    s.hero(caster).put_item("item_smoke_of_deceit", ally);
    s.advance(500.ms());
    s.observe(ally)
        .item("item_smoke_of_deceit")
        .has
        .assert_true();
    s.hero(ally).use_item("item_smoke_of_deceit").until_cast();
    s.observe(ally)
        .item("item_smoke_of_deceit")
        .has
        .assert_false();

    // 3. Silenced -> CAN cast Smoke.
    s.hero(caster)
        .item("item_smoke_of_deceit")
        .refresh()
        .control(Target::None, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(caster).use_item("item_smoke_of_deceit").until_cast();
    s.observe(caster)
        .item("item_smoke_of_deceit")
        .has
        .assert_false();

    // 4. Muted -> refused (hard-stopping rejection placed last).
    s.hero(caster)
        .item("item_smoke_of_deceit")
        .refresh()
        .mute(2.s());
    s.advance(100.ms());
    s.hero(caster)
        .try_use_item("item_smoke_of_deceit")
        .expect_any_rejected();
    s.observe(caster)
        .item("item_smoke_of_deceit")
        .has
        .assert_true();
}

/// Smoke of Deceit ends once an enemy hero's body, not only its middle, is within 1025.
#[test]
#[ignore = "pv3 RED: Smoke of Deceit holds while an enemy's hull is within its radius"]
fn smoke_of_deceit_ends_at_the_edge_of_an_enemy_body() {
    let (mut s, [sven, _foe]) = duel(
        Seat::rad(HeroId::SVEN)
            .level(10)
            .item("item_smoke_of_deceit"),
        dire(HeroId::PUDGE, 1045),
    );
    s.hero(sven).use_item("item_smoke_of_deceit").until_cast();
    s.advance(500.ms());
    s.observe(sven)
        .has_effect(effect("modifier_smoke_of_deceit"))
        .assert_false();
}
