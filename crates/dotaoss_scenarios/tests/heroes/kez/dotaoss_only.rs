//! What the client is told about Kez: the reach of his casts.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Grappling Claw's told reach stays at its first rank's: live 650/750/850/950 by rank, dotaoss 650 at every rank"]
fn grappling_claw_reach_grows_with_its_rank() {
    let (mut s, [kez]) = TestServer::arena([Seat::rad(HeroId::KEZ).level(20)]).build();
    let mut told = Vec::new();
    for _ in 0..4 {
        s.hero(kez).learn(Ab::GRAPPLING_CLAW, 1);
        s.advance(100.ms());
        told.push(s.view(kez).ability(Ab::GRAPPLING_CLAW).range);
    }
    assert_eq!(told[0], Some(650), "rank 1 is told right");
    assert_eq!(told, [650, 750, 850, 950].map(Some));
}
