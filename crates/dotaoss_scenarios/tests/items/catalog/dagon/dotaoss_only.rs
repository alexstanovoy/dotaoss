//! What the client is told of Dagon beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the reach told of Dagon leaves out the cast range it lends itself: live Dota 7029 tells 700, 730, 760, 790, 820 by tier, dotaoss 640 at each"]
fn the_reach_told_of_dagon_holds_its_own_cast_range_bonus() {
    // KV: `AbilityCastRange` 640 and `cast_range_bonus` 60 90 120 150 180, which it lends itself.
    let mut told = Vec::new();
    for tier in [
        "item_dagon",
        "item_dagon_2",
        "item_dagon_3",
        "item_dagon_4",
        "item_dagon_5",
    ] {
        let (mut s, [lina, _]) = TestServer::arena([
            Seat::rad(HeroId::LINA).item(tier),
            Seat::dire(HeroId::AXE).east(500),
        ])
        .passive()
        .build();
        s.advance(100.ms());
        s.observe(lina).alive.assert_true();
        told.push(s.view(lina).item(tier).range().unwrap());
    }
    assert_eq!(told, [700, 730, 760, 790, 820]);
}
