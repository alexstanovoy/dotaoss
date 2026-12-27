//! What the client is told about Bloodslinger: its holder-adjusted cast range and debuff tooltip
//! stats, read off live Dota 7.42a (build 7029).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Bloodslinger's told reach leaves out an Aether Lens (live: 1200 -> 1400; dotaoss: 1200 -> 1200)"]
fn bloodslinger_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_bloodslinger")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_bloodslinger").range().unwrap();
    assert_eq!(reach(&s), 1200);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 1400);
}
