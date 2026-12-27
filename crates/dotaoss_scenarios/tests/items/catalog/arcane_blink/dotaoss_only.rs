//! What the client is told about Arcane Blink (`item_arcane_blink`): how far it reaches in its
//! holder's hands.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// Live Dota 7.42a (`build 7029`): `GetEffectiveCastRange` for `item_arcane_blink` grows from
/// 1400 to 1600 with an Aether Lens (`+200` cast range).
#[test]
#[ignore = "pv3 RED: item_view omits holder cast range bonus on Arcane Blink: live 7029 1400 -> 1600 with Aether Lens, dotaoss 1400"]
fn arcane_blink_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_arcane_blink")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_arcane_blink").range().unwrap();
    // Control: bare Arcane Blink reach is 1400 in both engines.
    assert_eq!(reach(&s), 1400);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 1600);
}
