//! What the client is told about Lina: the reach of her casts.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 1275 with an Aether Lens, dotaoss 1075"]
fn dragon_slave_reach_includes_an_aether_lens() {
    let (mut s, [lina]) =
        TestServer::arena([Seat::rad(HeroId::LINA).level(10).learn(Ab::DRAGON_SLAVE, 1)]).build();
    assert_eq!(s.view(lina).ability(Ab::DRAGON_SLAVE).range, Some(1075));
    s.hero(lina).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(lina).ability(Ab::DRAGON_SLAVE).range, Some(1275));
}
