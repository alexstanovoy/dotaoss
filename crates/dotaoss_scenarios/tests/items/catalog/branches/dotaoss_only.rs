//! What the client is told about Iron Branch: how far it reaches in its holder's hands.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the holder's cast range bonus is missing from the told reach: live 600 with an Aether Lens, dotaoss 400"]
fn branches_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_branches")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_branches").range().unwrap();
    assert_eq!(reach(&s), 400);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 600);
}
