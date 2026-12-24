//! What the client is told about Venomancer: the clocks of his poisons and the reach of his casts.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Snakebite's told reach stays at its first rank's: live 600/650/700/750 by rank, dotaoss 600 at every rank"]
fn snakebite_reach_grows_with_its_rank() {
    let (mut s, [venomancer]) =
        TestServer::arena([Seat::rad(HeroId::VENOMANCER).level(20)]).build();
    let mut told = Vec::new();
    for _ in 0..4 {
        s.hero(venomancer).learn(Ab::SNAKEBITE, 1);
        s.advance(100.ms());
        told.push(s.view(venomancer).ability(Ab::SNAKEBITE).range);
    }
    assert_eq!(told[0], Some(600), "rank 1 is told right");
    assert_eq!(told, [600, 650, 700, 750].map(Some));
}

#[test]
#[ignore = "pv3 RED: Venomous Gale's told reach ignores Aghanim's Shard: live 1000, dotaoss 800"]
fn venomous_gale_reach_grows_with_a_shard() {
    let (mut s, [venomancer]) = TestServer::arena([Seat::rad(HeroId::VENOMANCER)
        .level(12)
        .learn(Ab::VENOMOUS_GALE, 1)])
    .build();
    let reach = |s: &TestServer| s.view(venomancer).ability(Ab::VENOMOUS_GALE).range;
    assert_eq!(reach(&s), Some(800));
    s.hero(venomancer).shard();
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(1000));
}
