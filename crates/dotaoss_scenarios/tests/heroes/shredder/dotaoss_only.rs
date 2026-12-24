//! What a player is told of how far Timbersaw's spells reach.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: a spell's told reach stays that of rank 1, where Dota's grows with its rank (live act 750, 900, 1050, 1200; dotaoss 750 four times)"]
fn timber_chain_tells_the_reach_of_its_rank() {
    // Dota 7029: `GetCastRange` 750, 900, 1050 and 1200. The game itself casts it that far here
    // too: only the number a player sees, and the ring drawn from it, are wrong.
    let (mut s, [timber, _]) = TestServer::arena([
        Seat::rad(HeroId::SHREDDER).level(20),
        Seat::dire(HeroId::AXE).east(1500).level(20),
    ])
    .passive()
    .build();
    let mut told = Vec::new();
    for _ in 1..=4 {
        s.hero(timber).learn(Ab::TIMBER_CHAIN, 1);
        s.advance(100.ms());
        told.push(s.view(timber).ability(Ab::TIMBER_CHAIN).range);
    }
    assert_eq!(told, [Some(750), Some(900), Some(1050), Some(1200)]);
}
