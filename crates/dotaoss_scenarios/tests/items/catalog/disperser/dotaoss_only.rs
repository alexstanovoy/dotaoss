//! What the client is told about Disperser: how far it reaches in its holder's hands.

use dotaoss_proto::HeroId;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the holder's cast range bonus is missing from the told reach: live 800 with an Aether Lens, dotaoss 600"]
fn disperser_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_disperser")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_disperser").range;
    assert_eq!(reach(&s), 600);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 800);
}
