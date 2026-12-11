//! DOTA_BUG candidates for the owner's ruling: live Dota 7.42a (build 6997) contradicts its own
//! data here, and bota follows the data. Each test asserts the data's rule and passes in bota.

use bota_proto::{AbilityId as Ab, HeroId, fixed};
use bota_testkit::{DurationExt, Seat, TestServer, arena_east};

/// Crystal Clone slides `hop_distance` 275 units. Dota 7.42a is wrong here: it slides 304, its
/// 916.7 units per second for one tick more than `hop_duration` 0.3 s (oracle probe: 30.5 units a
/// tick for ten ticks).
#[test]
fn dota_bug_crystal_clone_slides_its_hop_distance() {
    let (mut s, [cm, _]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .shard()
            .facing(arena_east(600))
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .expect_dota_bug(
        "dota-742a-crystal-clone-hop-overshoot",
        "Crystal Clone must slide its 275-unit hop_distance, not one tick of motion more",
    )
    .build();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, arena_east(600))
        .until_cast();
    s.advance(600.ms());
    s.observe(cm).pos.assert_near(arena_east(275), fixed!(0.01));
}
