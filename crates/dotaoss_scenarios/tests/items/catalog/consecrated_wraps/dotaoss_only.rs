//! What a client is told of Consecrated Wraps (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario.

use dotaoss_core::effect_def;
use dotaoss_proto::{DamageKind, HeroId, Inflictor, ItemView};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, item};

fn wrapped() -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::LION).item("item_consecrated_wraps"),
        Seat::dire(HeroId::LINA).east(600),
    ])
    .passive()
    .with_spectator()
    .build()
}

#[test]
#[ignore = "pv3 RED: an item with charges tells no clock for the charge it is regaining (stock: one back every 4 s; dotaoss: the same view 1 s and 3 s after the hit)"]
fn consecrated_wraps_tell_how_far_their_next_charge_is() {
    // Stock data: a charge comes back every 4 s. Dota draws the sweep of it over the icon; live
    // the charge is there 4 s after the last hit. dotaoss tells the same item one second and
    // three seconds into it.
    let (mut s, [lion, lina]) = wrapped();
    s.hero(lina).hit(lion, 50, DamageKind::Pure);
    let told = |s: &TestServer| -> ItemView { *s.view(lion).item("item_consecrated_wraps") };
    s.advance(1.s());
    let after_one = told(&s);
    s.advance(2.s());
    let after_three = told(&s);
    // Control: both are mid-recharge, with the charge still to come.
    assert_eq!([after_one.charges, after_three.charges], [Some(0); 2]);
    assert_ne!(
        after_one, after_three,
        "nothing told says how far the recharge is"
    );
}

#[test]
#[ignore = "pv3 RED: the barrier of Consecrated Wraps shows its points as a stack count (live: count 0; dotaoss: 360)"]
fn consecrated_wraps_barrier_row_has_no_stack_count() {
    // Live, `modifier_item_consecrated_wraps_auto_barrier`: GetStackCount 0, GetDuration 5.0.
    // dotaoss tells a count of 360, the points of the barrier.
    let (mut s, [lion, lina]) = wrapped();
    s.hero(lina).hit(lion, 50, DamageKind::Pure);
    let view = s.view(lion);
    let row = view
        .effect_from(Inflictor::Item(item("item_consecrated_wraps")))
        .expect("the barrier is told");
    // Control: the points have a place of their own.
    assert_eq!(view.barrier_remaining(row.id), 360);
    assert_eq!(row.stacks, None);
}

#[test]
#[ignore = "pv3 RED: the barrier of Consecrated Wraps goes by a name that no modifier of Dota has (live: modifier_item_consecrated_wraps_auto_barrier; dotaoss: modifier_item_consecrated_wraps_barrier)"]
fn consecrated_wraps_barrier_has_the_name_of_dota() {
    let (mut s, [lion, lina]) = wrapped();
    s.hero(lina).hit(lion, 50, DamageKind::Pure);
    let row = s
        .view(lion)
        .effect_from(Inflictor::Item(item("item_consecrated_wraps")))
        .expect("the barrier is told");
    // Live. dotaoss: `modifier_item_consecrated_wraps_barrier`, which has no tooltip.
    assert_eq!(
        effect_def(row.id).map(|def| def.key),
        Some("modifier_item_consecrated_wraps_auto_barrier")
    );
}
