//! What the client is told of Skypiercer's cast range beside live Dota 7.42a build 7029.
//!
//! Expected values were read off live build 7029 via `GetEffectiveCastRange`.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: item_view reports bare KV cast range without holder cast-range bonuses such as Aether Lens (live Dota 7029 GetEffectiveCastRange 700; dotaoss 500)"]
fn skypiercer_reach_includes_an_aether_lens() {
    // Live Dota 7029: bare Skypiercer cast range is 500; carrying Aether Lens (+200) raises
    // `GetEffectiveCastRange` to 700.
    let (mut s, [es]) =
        TestServer::arena([Seat::rad(HeroId::EARTHSHAKER).item("item_skypiercer")]).build();
    let reach = |s: &TestServer| s.view(es).item("item_skypiercer").range().unwrap();
    assert_eq!(reach(&s), 500);
    s.hero(es).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 700);
}
