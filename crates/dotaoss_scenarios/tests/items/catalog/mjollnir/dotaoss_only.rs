//! What the client is told about Mjollnir: how far it reaches in its holder's hands.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn mjollnir_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_mjollnir")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_mjollnir").range().unwrap();
    assert_eq!(reach(&s), 800);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 1000);
}
