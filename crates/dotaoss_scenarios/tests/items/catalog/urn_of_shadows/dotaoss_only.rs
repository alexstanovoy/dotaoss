//! What the client is told about Urn of Shadows beside live Dota 7.42a (`build 7029`).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
#[ignore = "pv3 RED: Urn of Shadows told cast range ignores Aether Lens (live Dota 7029: 950 with Aether Lens; dotaoss: 750)"]
fn urn_of_shadows_told_reach_includes_an_aether_lens() {
    // Live Dota 7029: Urn of Shadows GetEffectiveCastRange is 750 bare and 950 with Aether Lens.
    let (mut s, [hero]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_urn_of_shadows")]).build();
    let reach = |s: &TestServer| {
        s.view(hero)
            .item(item("item_urn_of_shadows"))
            .range()
            .unwrap()
    };
    // Control: bare reach is 750.
    assert_eq!(reach(&s), 750);
    s.hero(hero).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 950);
}
