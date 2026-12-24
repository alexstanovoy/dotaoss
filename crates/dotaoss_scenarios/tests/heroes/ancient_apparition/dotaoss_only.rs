//! What the client is told of Ancient Apparition beside live Dota 7.42a build 7029: a view is no `observe()`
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
#[ignore = "pv3 RED: the button of Ice Blast stays beside its release while the blast flies: live Dota 7029 shows [Cold Feet, Ice Vortex, Chilling Touch, Release], dotaoss [Cold Feet, Ice Vortex, Chilling Touch, Ice Blast, Release]"]
fn the_release_takes_the_place_of_ice_blast_while_the_blast_flies() {
    let (mut s, [aa, axe]) = TestServer::arena([
        Seat::rad(HeroId::ANCIENT_APPARITION)
            .level(18)
            .max_abilities(),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    // Control: the bar at rest.
    s.observe(aa).alive.assert_true();
    assert_eq!(
        bar(&s, aa),
        [
            Ab::COLD_FEET,
            Ab::ICE_VORTEX,
            Ab::CHILLING_TOUCH,
            Ab::ICE_BLAST
        ]
    );
    s.hero(aa)
        .cast_on(Ab::ICE_BLAST, arena_east(3000))
        .until_cast();
    s.advance(200.ms());
    s.observe(axe).alive.assert_true();
    assert_eq!(
        bar(&s, aa),
        [
            Ab::COLD_FEET,
            Ab::ICE_VORTEX,
            Ab::CHILLING_TOUCH,
            Ab::ICE_BLAST_RELEASE
        ]
    );
}
