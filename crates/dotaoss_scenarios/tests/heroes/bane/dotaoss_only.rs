//! What the client is told about Bane: his bar while a Nightmare holds and what Enfeeble leaves of a reach.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Nightmare End is told last and Nightmare stays on the bar: live [Enfeeble, Brain Sap, Nightmare End, Fiend's Grip], dotaoss [Enfeeble, Brain Sap, Nightmare, Fiend's Grip, Nightmare End]"]
fn nightmare_end_takes_nightmares_slot_while_it_holds() {
    let (mut s, [bane, foe]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(12).learn(Ab::NIGHTMARE, 4),
        Seat::dire(HeroId::LION).east(400).passive(),
    ])
    .build();
    let bar = |s: &TestServer| -> Vec<Ab> {
        let hero = s.view(bane);
        let shown = hero.abilities.iter().filter(|a| a.visible);
        shown.map(|a| a.id).collect()
    };
    let [enfeeble, sap, grip] = [Ab::ENFEEBLE, Ab::BRAIN_SAP, Ab::FIENDS_GRIP];
    assert_eq!(bar(&s), [enfeeble, sap, Ab::NIGHTMARE, grip]);

    s.hero(bane).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.advance(500.ms());
    assert_eq!(bar(&s), [enfeeble, sap, Ab::NIGHTMARE_END, grip]);
}

#[test]
#[ignore = "pv3 RED: Enfeeble's cast range cut is missing from its victim's told reach: live 1000 becomes 700 under rank 4, dotaoss stays 1000"]
fn enfeeble_shortens_the_told_reach_of_its_victim() {
    let (mut s, [bane, victim]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(12).learn(Ab::ENFEEBLE, 4),
        Seat::dire(HeroId::BANE)
            .east(400)
            .level(12)
            .learn(Ab::ENFEEBLE, 4)
            .passive(),
    ])
    .build();
    assert_eq!(s.view(victim).ability(Ab::ENFEEBLE).range, Some(1000));
    s.hero(bane).cast_on(Ab::ENFEEBLE, victim).until_cast();
    s.advance(200.ms());
    assert_eq!(s.view(victim).ability(Ab::ENFEEBLE).range, Some(700));
}
