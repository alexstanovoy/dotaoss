//! What the client is told about Roshan's Banner: how far planting reaches in its holder's hands
//! (Dota 7.42a build 7029).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the holder's cast range bonus is missing from Roshan's Banner's told reach: live 1400 with an Aether Lens, dotaoss 1200"]
fn roshans_banner_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_roshans_banner")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_roshans_banner").range().unwrap();
    // Control: bare KV cast range.
    assert_eq!(reach(&s), 1200);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 1400);
}
