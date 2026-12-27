//! What the client is told about Rod of Atos: how far Cripple reaches in its holder's hands
//! (Dota 7.42a build 7029).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the holder's cast range bonus is missing from Rod of Atos's told reach: live 1300 with an Aether Lens, dotaoss 1100"]
fn rod_of_atos_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_rod_of_atos")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_rod_of_atos").range().unwrap();
    // Control: bare KV cast range.
    assert_eq!(reach(&s), 1100);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 1300);
}
