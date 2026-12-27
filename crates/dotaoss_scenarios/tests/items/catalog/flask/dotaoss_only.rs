//! What the client is told about Healing Salve beside live Dota 7.42a (`build 7029`).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
#[ignore = "pv3 RED: Healing Salve told cast range ignores Aether Lens (live Dota 7029: 450 with Aether Lens; dotaoss: 250)"]
fn flask_told_reach_includes_an_aether_lens() {
    // Live Dota 7029: Healing Salve GetEffectiveCastRange is 250 bare and 450 with Aether Lens.
    let (mut s, [hero]) = TestServer::arena([Seat::rad(HeroId::LION).item("item_flask")]).build();
    let reach = |s: &TestServer| s.view(hero).item(item("item_flask")).range().unwrap();
    // Control: bare reach is 250.
    assert_eq!(reach(&s), 250);
    s.hero(hero).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 450);
}
