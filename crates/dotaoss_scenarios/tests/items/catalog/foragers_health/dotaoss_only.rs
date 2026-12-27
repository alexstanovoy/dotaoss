//! What the client is told about Forager's Health (`item_foragers_health`), read off live
//! Dota 7.42a (build 7029).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Forager's Health told reach leaves out an Aether Lens (live: 250 -> 450; dotaoss: 250 -> 250)"]
fn foragers_health_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_foragers_health")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_foragers_health").range().unwrap();
    assert_eq!(reach(&s), 250);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 450);
}
