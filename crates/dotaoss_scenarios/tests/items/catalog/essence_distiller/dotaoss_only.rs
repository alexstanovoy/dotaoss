//! What the client is told about Essence Distiller, read off live Dota 7029.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
#[ignore = "pv3 RED: Essence Distiller told cast range omits Aether Lens (+200): live 1050, Rust 850"]
fn essence_distiller_told_reach_includes_aether_lens() {
    // Live Dota 7029 (`GetEffectiveCastRange`): Essence Distiller bare cast range is 850 and grows
    // to 1050 with Aether Lens (+200).
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_essence_distiller"),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    // Control: bare told cast range is 850.
    assert_eq!(
        s.view(hero)
            .item(item("item_essence_distiller"))
            .range()
            .unwrap(),
        850
    );

    s.hero(hero).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(
        s.view(hero)
            .item(item("item_essence_distiller"))
            .range()
            .unwrap(),
        1050
    );
}
