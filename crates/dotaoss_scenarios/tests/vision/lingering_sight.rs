//! How long a spell keeps its spot in sight for the side of its caster.

use dotaoss_proto::{AbilityId as Ab, HeroId, Team};
use dotaoss_scenarios::helpers::fountain;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

/// Live 7029: the spot is in sight from the cast on for 5.7 s, 1.7 s to the blast and the
/// `vision_duration` of 4 s after it.
#[test]
fn a_sun_strike_keeps_its_spot_in_sight_for_four_seconds_after_the_blast() {
    let (mut s, [invoker, lina]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .at(fountain(Team::Radiant))
            .skills(&[(Ab::QUAS, 7), (Ab::WEX, 7), (Ab::EXORT, 7)]),
        Seat::dire(HeroId::LINA).level(25).at(arena_east(900)),
    ])
    .with_fog()
    .passive()
    .build();
    for orb in [Ab::EXORT, Ab::EXORT, Ab::EXORT, Ab::INVOKE] {
        s.hero(invoker).cast(orb);
        s.advance(100.ms());
    }
    // Control: nobody of Invoker's side sees Lina, who stands 300 units from the spot.
    assert!(!s.can_see(invoker, lina));
    s.hero(invoker)
        .cast_on(Ab::SUN_STRIKE, arena_east(600))
        .until_cast();
    let seen = [1.0, 2.0, 2.0, 0.5, 0.5].map(|wait| {
        s.advance(wait.s());
        s.can_see(invoker, lina)
    });
    // After 1, 3, 5, 5.5 and 6 seconds.
    assert_eq!(seen, [true, true, true, true, false]);
}
