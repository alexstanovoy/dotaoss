//! What the client is told about Bane: his bar while a Nightmare holds and what Enfeeble leaves of a reach.

use dotaoss_core::effect_def;
use dotaoss_proto::{AbilityId as Ab, ActionPhase, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn nightmare_end_takes_nightmares_slot_while_it_holds() {
    let (mut s, [bane, foe]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(12).learn(Ab::NIGHTMARE, 4),
        Seat::dire(HeroId::LION).east(400).passive(),
    ])
    .build();
    let bar = |s: &TestServer| -> Vec<Ab> {
        let hero = s.view(bane);
        let shown = hero.visible_abilities();
        shown.map(|a| a.id).collect()
    };
    let [enfeeble, sap, grip] = [Ab::ENFEEBLE, Ab::BRAIN_SAP, Ab::FIENDS_GRIP];
    assert_eq!(bar(&s), [enfeeble, sap, Ab::NIGHTMARE, grip]);

    s.hero(bane).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.advance(500.ms());
    assert_eq!(bar(&s), [enfeeble, sap, Ab::NIGHTMARE_END, grip]);
}

#[test]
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
    assert_eq!(s.view(victim).ability(Ab::ENFEEBLE).range(), Some(1000));
    s.hero(bane).cast_on(Ab::ENFEEBLE, victim).until_cast();
    s.advance(200.ms());
    assert_eq!(s.view(victim).ability(Ab::ENFEEBLE).range(), Some(700));
}

#[test]
fn scepter_fiends_grip_illusions_tell_their_own_modifier_name() {
    // Live Dota 7029: when Bane with Scepter casts Fiend's Grip and stops channeling, the two
    // Scepter illusions hold the victim under `modifier_bane_fiends_grip_cast_illusion` (not
    // `modifier_bane_fiends_grip`).
    let (mut s, [bane, sven]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(18)
            .learn(Ab::FIENDS_GRIP, 3)
            .scepter(),
        Seat::dire(HeroId::SVEN).east(300).item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, sven).until_cast();
    s.advance(200.ms());
    s.hero(bane).stop();
    s.advance(200.ms());
    let grip_mods: Vec<_> = s
        .view(sven)
        .effects
        .iter()
        .filter_map(|row| effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("fiends_grip"))
        .collect();
    assert_eq!(
        grip_mods,
        [
            "modifier_bane_fiends_grip_cast_illusion",
            "modifier_bane_fiends_grip_cast_illusion",
        ]
    );
}

/// Dota: the images a scepter raises beside Bane channel the Grip themselves.
#[test]
#[ignore = "pv3 RED: the images of a scepter's Fiend's Grip stand idle (live they channel)"]
fn the_images_of_a_fiends_grip_channel_it() {
    let (mut s, [bane, foe]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(18)
            .learn(Ab::FIENDS_GRIP, 3)
            .scepter(),
        Seat::dire(HeroId::AXE).east(500).items(["item_heart"; 2]),
    ])
    .passive()
    .build();
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, foe).until_cast();
    s.advance(700.ms());
    let images = s.find_units(bane, |unit| unit.is_illusion && unit.hp > 0);
    assert!(!images.is_empty(), "control: the scepter raises images");
    for image in images {
        let action = s.unit_view(image).action;
        assert!(
            action.is_some_and(|it| it.phase == ActionPhase::Channel),
            "{action:?}"
        );
    }
}
