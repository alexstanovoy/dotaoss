//! What the client is told about Spirit Vessel: how far it reaches in its holder's hands.

use dotaoss_proto::HeroId;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the holder's cast range bonus is missing from the told reach: live 950 with an Aether Lens, dotaoss 750"]
fn spirit_vessel_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_spirit_vessel")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_spirit_vessel").range;
    assert_eq!(reach(&s), 750);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 950);
}
