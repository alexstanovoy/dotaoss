//! What the client is told of Bex beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

/// The buttons shown, in order.
fn bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    s.view(seat)
        .abilities
        .iter()
        .filter(|button| button.visible)
        .map(|button| button.id)
        .collect()
}

#[test]
#[ignore = "pv3 RED: the button that stops Shriek takes its place a tick late: on the tick of the cast live Dota 7029 shows [Horrors, Grasp, Stop, Howling Mass], dotaoss [Horrors, Grasp, Shriek, Howling Mass]"]
fn the_stop_button_stands_in_for_shriek_from_the_tick_it_is_cast() {
    let (mut s, [bex, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(400))
        .until_cast();
    let on_the_tick = bar(&s, bex);
    let stopping = [
        Ab::BEX_COSMIC_HORRORS,
        Ab::BEX_ELDRITCH_GRASP,
        Ab::BEX_SHRIEK_STOP,
        Ab::BEX_HOWLING_MASS,
    ];
    // Control: half a second in.
    s.advance(500.ms());
    s.observe(axe).alive.assert_true();
    assert_eq!(bar(&s, bex), stopping, "half a second in");
    assert_eq!(on_the_tick, stopping, "on the tick of the cast");
}
