//! What the client is told about Meepo: his bar while he carries someone and the reach of his casts.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

use super::MEEPO_CLONE_KEY;

#[test]
#[ignore = "pv3 RED: Divided We Stand stays on the bar beside Fling: live [Earthbind, Poof, Ransack, Fling], dotaoss [Earthbind, Poof, Ransack, Divided We Stand, Fling]"]
fn fling_takes_the_slot_of_divided_we_stand_while_carrying() {
    let (mut s, [meepo]) = TestServer::arena([Seat::rad(HeroId::MEEPO)
        .level(24)
        .learn(Ab::DIVIDED_WE_STAND, 1)
        .shard()
        .passive()])
    .build();
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    let bar = |s: &TestServer| -> Vec<Ab> {
        let hero = s.view(meepo);
        let shown = hero.abilities.iter().filter(|a| a.visible());
        shown.map(|a| a.id).collect()
    };
    let ending = |last| [Ab::EARTHBIND, Ab::POOF, Ab::RANSACK, last];
    assert_eq!(bar(&s), ending(Ab::DIVIDED_WE_STAND));

    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, clone)
        .until_cast();
    s.advance(500.ms());
    assert_eq!(bar(&s), ending(Ab::FLING_RELEASE));
}

#[test]
#[ignore = "pv3 RED: Earthbind's told reach stays at its first rank's: live 750/900/1050/1200 by rank, dotaoss 750 at every rank"]
fn earthbind_reach_grows_with_its_rank() {
    let (mut s, [meepo]) = TestServer::arena([Seat::rad(HeroId::MEEPO).level(20)]).build();
    let mut told = Vec::new();
    for _ in 0..4 {
        s.hero(meepo).learn(Ab::EARTHBIND, 1);
        s.advance(100.ms());
        told.push(s.view(meepo).ability(Ab::EARTHBIND).range());
    }
    assert_eq!(told[0], Some(750), "rank 1 is told right");
    assert_eq!(told, [750, 900, 1050, 1200].map(Some));
}
