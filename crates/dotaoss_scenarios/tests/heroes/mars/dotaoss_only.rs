//! What the client is told about Mars: the reach of his casts.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 600 with an Aether Lens, dotaoss 400"]
fn arena_of_blood_reach_includes_an_aether_lens() {
    let (mut s, [mars]) = TestServer::arena([Seat::rad(HeroId::MARS)
        .level(12)
        .learn(Ab::ARENA_OF_BLOOD, 1)])
    .build();
    let reach = |s: &TestServer| s.view(mars).ability(Ab::ARENA_OF_BLOOD).range;
    assert_eq!(reach(&s), Some(400));
    s.hero(mars).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(600));
}
