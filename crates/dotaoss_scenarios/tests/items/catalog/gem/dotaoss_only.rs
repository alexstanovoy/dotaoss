//! What the client is told about Gem of True Sight: how far its active True Sight scan reaches
//! in its holder's hands (Dota 7.42a build 7029).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the holder's cast range bonus is missing from Gem of True Sight's told reach: live 500 with an Aether Lens, dotaoss 300"]
fn gem_scan_reach_includes_an_aether_lens() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).item("item_gem")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_gem").range().unwrap();
    // Control: bare KV cast range.
    assert_eq!(reach(&s), 300);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 500);
}
