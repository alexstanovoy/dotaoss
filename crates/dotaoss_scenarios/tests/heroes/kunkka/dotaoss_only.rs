//! What the client is told about Kunkka: his bar while X marks a spot and the reach of his casts.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Return is told last and X Marks the Spot stays on the bar: live [Torrent, Tidebringer, Return, Admiral's Rum, Ghostship], dotaoss [Torrent, Tidebringer, X Marks the Spot, Admiral's Rum, Ghostship, Return]"]
fn return_takes_the_slot_of_x_marks_the_spot() {
    let (mut s, [kunkka, foe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .level(12)
            .learn(Ab::X_MARKS_THE_SPOT, 4),
        Seat::dire(HeroId::LION).east(500).passive(),
    ])
    .build();
    let bar = |s: &TestServer| -> Vec<Ab> {
        let hero = s.view(kunkka);
        let shown = hero.abilities.iter().filter(|a| a.visible());
        shown.map(|a| a.id).collect()
    };
    let around = |third| {
        [
            Ab::TORRENT,
            Ab::TIDEBRINGER,
            third,
            Ab::ADMIRALS_RUM,
            Ab::GHOSTSHIP,
        ]
    };
    assert_eq!(bar(&s), around(Ab::X_MARKS_THE_SPOT));

    s.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, foe)
        .until_cast();
    s.advance(500.ms());
    assert_eq!(bar(&s), around(Ab::KUNKKA_RETURN));
}

#[test]
#[ignore = "pv3 RED: X Marks the Spot's told reach stays at its first rank's: live 675/750/875/1000 by rank, dotaoss 675 at every rank"]
fn x_marks_the_spot_reach_grows_with_its_rank() {
    let (mut s, [kunkka]) = TestServer::arena([Seat::rad(HeroId::KUNKKA).level(20)]).build();
    let mut told = Vec::new();
    for _ in 0..4 {
        s.hero(kunkka).learn(Ab::X_MARKS_THE_SPOT, 1);
        s.advance(100.ms());
        told.push(s.view(kunkka).ability(Ab::X_MARKS_THE_SPOT).range());
    }
    assert_eq!(told[0], Some(675), "rank 1 is told right");
    assert_eq!(told, [675, 750, 875, 1000].map(Some));
}
