//! What the client is told about Nature's Prophet: the reach of his casts.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Sprout's told reach stays at its first rank's: live 625/700/775/850 by rank, dotaoss 625 at every rank"]
fn sprout_reach_grows_with_its_rank() {
    let (mut s, [furion]) = TestServer::arena([Seat::rad(HeroId::FURION).level(20)]).build();
    let mut told = Vec::new();
    for _ in 0..4 {
        s.hero(furion).learn(Ab::SPROUT, 1);
        s.advance(100.ms());
        told.push(s.view(furion).ability(Ab::SPROUT).range);
    }
    assert_eq!(told[0], Some(625), "rank 1 is told right");
    assert_eq!(told, [625, 700, 775, 850].map(Some));
}
