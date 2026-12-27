//! What a client is told of the reach of Dagon (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! `GetEffectiveCastRange` of the item on a dedicated build 7029 server.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// The reach told of `item` in the hands of a Lion who holds nothing else.
fn told_reach(item: &str) -> i32 {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item(item),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .with_spectator()
    .build();
    s.advance(100.ms());
    s.view(lion).item(item).range().unwrap()
}

#[test]
#[ignore = "pv3 RED: the told reach of an item leaves out the cast range its owner's items add (live: 760 and 820; dotaoss: 640 and 640)"]
fn dagon_told_reach_includes_its_own_cast_range() {
    // Stock data: AbilityCastRange 640, and cast_range_bonus 120 of a Dagon 3 and 180 of a Dagon 5
    // to whoever carries it. Live they reach 760 and 820. dotaoss casts them that far and tells
    // 640 for both.
    assert_eq!(["item_dagon_3", "item_dagon_5"].map(told_reach), [760, 820]);
}
