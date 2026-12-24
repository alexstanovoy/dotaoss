//! What the client is told about Ash Legion Shield: its barrier and its effect.

use dotaoss_proto::{EffectId as Ef, HeroId};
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
