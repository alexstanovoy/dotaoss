//! What the client is told about Ash Legion Shield: its barrier and its effect.

use dotaoss_proto::{EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

/// The block it has left is told as a barrier. Its effect counts nothing.
#[test]
#[ignore = "pv3 RED: Ash Legion Shield's effect tells its block as a count of stacks: live 0, dotaoss 180"]
fn ash_legion_shields_effect_counts_no_stacks() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).neutral(
        1,
        "item_ash_legion_shield",
        Some(item("item_enhancement_brawny")),
    )])
    .build();
    s.hero(lion).use_neutral();
    s.advance(200.ms());
    let effect = Ef::ASH_LEGION_SHIELD;
    assert_eq!(s.view(lion).barrier_remaining(effect), 180);
    assert_eq!(s.view(lion).effect_stacks(effect), None);
}

/// The carrier takes a flat -20 movement speed slow while Ash Legion Shield is active.
#[test]
#[ignore = "pv3 RED: effect_stat has no row for Ash Legion Shield's -20 carrier slow: live -20 MS on carrier, dotaoss None"]
fn ash_legion_shield_has_a_stat_row_for_its_carrier_slow() {
    use dotaoss_core::{Laying, effect_stat};
    let laying = Laying::unbonused(0).with_item(item("item_ash_legion_shield"), 1, 0);
    let ms = effect_stat(Ef::ASH_LEGION_SHIELD, &laying).map(|s| s.delta.move_speed);
    assert_eq!(ms, Some(-20));
}
