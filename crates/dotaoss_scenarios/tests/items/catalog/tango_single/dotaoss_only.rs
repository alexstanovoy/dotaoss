//! What the client is told about Tango (Shared) (`item_tango_single`), read off live
//! Dota 7.42a (build 7029).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Tango (Shared) told reach leaves out an Aether Lens (live: 165 -> 365; dotaoss: 165 -> 165)"]
fn tango_single_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_tango_single")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_tango_single").range().unwrap();
    assert_eq!(reach(&s), 165);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 365);
}
