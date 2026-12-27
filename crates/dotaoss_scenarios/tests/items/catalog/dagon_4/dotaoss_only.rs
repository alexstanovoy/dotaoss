//! What the client is told of Dagon 4's reach (Dota 7.42a, build 7029).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Dagon 4 GetCastRange includes its own +150 cast range bonus on live 7029 (790); dotaoss ItemView.range reports bare KV range (640)"]
fn dagon_4_told_reach_includes_its_own_cast_range_bonus() {
    // Live Dota 7029 (`GetEffectiveCastRange`): Dagon 4 (base 640 + its own +150 cast_range_bonus)
    // reports reach 790 while carried alone.
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_dagon_4"),
        Seat::dire(HeroId::SVEN).east(1000),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    assert_eq!(s.view(lion).item("item_dagon_4").range().unwrap(), 790);
}
