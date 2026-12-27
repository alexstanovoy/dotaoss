//! What the client is told about Battle Fury, read off live Dota 7.42a (build 7029) with
//! `GetEffectiveCastRange`.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Battle Fury's told Chop Tree reach leaves out Aether Lens: live Dota 7029 \
            reads 550 (350 + 200), dotaoss reads 350"]
fn bfury_reach_includes_an_aether_lens() {
    let (mut s, [pudge]) = TestServer::arena([Seat::rad(HeroId::PUDGE).item("item_bfury")]).build();
    let reach = |s: &TestServer| s.view(pudge).item("item_bfury").range().unwrap();
    assert_eq!(reach(&s), 350);
    s.hero(pudge).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 550);
}
