//! What the client is told about Bloodthorn: how far it reaches in its holder's hands.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the holder's cast range bonus is missing from the told reach: live 1100 with an Aether Lens, dotaoss 900"]
fn bloodthorn_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_bloodthorn")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_bloodthorn").range().unwrap();
    assert_eq!(reach(&s), 900);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 1100);
}
