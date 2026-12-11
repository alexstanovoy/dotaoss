//! Pending or resolved engine discrepancies on clear ground in build 6997.

use bota_proto::{AbilityId as Ab, HeroId, fixed};
use bota_testkit::{DurationExt, Seat, TestServer, arena_east};

/// Crystal Clone travels 275 units. The previously reported extra step did not
/// reproduce on clear ground. Only the accumulated float rounding is permitted.
#[test]
fn dota_bug_crystal_clone_slides_its_hop_distance() {
    let (mut s, [cm, _]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .shard()
            .facing(arena_east(600))
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, arena_east(600))
        .until_cast();
    s.advance(600.ms());
    s.observe(cm).pos.assert_near(arena_east(275), fixed!(0.01));
}
