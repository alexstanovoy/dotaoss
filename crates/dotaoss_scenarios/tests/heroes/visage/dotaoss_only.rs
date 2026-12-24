//! What the client is told about Visage: the layers of his cloak and the reach of his casts.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Gravekeeper's Cloak tells no count of its layers: live 4, dotaoss none"]
fn gravekeepers_cloak_counts_its_layers() {
    let (mut s, [visage]) = TestServer::arena([Seat::rad(HeroId::VISAGE)
        .level(12)
        .learn(Ab::GRAVEKEEPERS_CLOAK, 4)])
    .build();
    s.advance(300.ms());
    let cloak = s.view(visage).effect(Ef::GRAVEKEEPERS_CLOAK);
    assert_eq!(cloak.expect("worn from the start").ticks_total, None);
    let layers = s.view(visage).effect_stacks(Ef::GRAVEKEEPERS_CLOAK);
    assert_eq!(layers, Some(4));
}

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 825 with an Aether Lens, dotaoss 625"]
fn grave_chill_reach_includes_an_aether_lens() {
    let (mut s, [visage]) = TestServer::arena([Seat::rad(HeroId::VISAGE)
        .level(12)
        .learn(Ab::GRAVE_CHILL, 1)])
    .build();
    let reach = |s: &TestServer| s.view(visage).ability(Ab::GRAVE_CHILL).range;
    assert_eq!(reach(&s), Some(625));
    s.hero(visage).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(825));
}
