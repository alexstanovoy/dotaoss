//! What the client is told about Quelling Blade (`item_quelling_blade`): its told cast reach.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Quelling Blade's told item reach omits cast range bonuses: live 550 with an Aether Lens, dotaoss 350"]
fn quelling_blade_reach_includes_an_aether_lens() {
    // Live Dota 7029 `GetEffectiveCastRange`: 350 base, 550 with Aether Lens.
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).item("item_quelling_blade")])
        .passive()
        .build();
    let reach = |s: &TestServer| {
        s.view(lion)
            .try_item("item_quelling_blade")
            .unwrap()
            .range()
            .unwrap()
    };
    assert_eq!(reach(&s), 350);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 550);
}
