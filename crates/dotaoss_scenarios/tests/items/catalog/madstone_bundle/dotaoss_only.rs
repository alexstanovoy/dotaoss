//! What the client can ask for and is told about Madstone. `observe()` does not see it; the button
//! below is the stock Hero Demo addon's, in its own words.

use dotaoss_client::hero_demo::{AddonEffect, DemoState, hero_demo_cheats};
use dotaoss_core::DEMO_ID;
use dotaoss_proto::{Cheat, RulePreset};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: the Madstone button of Hero Demo does nothing: OnGiveMadstoneButtonPressed \
            calls AddItemByName( \"item_madstone_bundle\" ), Rust has no cheat for it"]
fn hero_demo_madstone_button_gives_madstone() {
    let (s, [sven]) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .seats([Seat::rad(Hero::SVEN)])
        .build();
    let state = DemoState {
        cheats: s.view_of(sven).cheats.expect("a demo reports its switches"),
        night: false,
        invulnerable: false,
        hero_at: s.view(sven).as_view().pos,
    };
    let words = |list: &[&str]| {
        list.iter()
            .map(|word| (*word).to_owned())
            .collect::<Vec<_>>()
    };
    let calls = words(&["GetSelectedHeroEntity", "AddItemByName"]);
    let strings = words(&["item_madstone_bundle"]);
    let button = AddonEffect {
        event: "GiveMadstoneButtonPressed",
        calls: &calls,
        strings: &strings,
        constants: &[],
        other_team: None,
        argument: None,
    };
    let cheats = hero_demo_cheats(&button, &state);
    assert!(matches!(cheats[..], [Cheat::Madstone { .. }]), "{cheats:?}");
}

#[test]
#[ignore = "pv3 RED: no event tells of a gain of Madstone: live flashes its amount at the counter, \
            Rust sends no event that names it"]
fn gain_of_madstone_is_told_by_an_event() {
    let (mut s, [sven, _]) = duel(Seat::rad(Hero::SVEN), dire(Hero::LINA, 900));
    s.advance(100.ms());
    let before = s.checkpoint();
    s.hero(sven).madstone(2);
    s.advance(100.ms());
    // Control: the two are his.
    let offer = s.player(sven).neutral_offer().cloned().expect("an offer");
    assert_eq!(offer.madstone, 2);
    // No kind of event is there yet to match on, so the test looks for its name.
    let events = s.events_for(sven).since(before);
    let mut kinds = events.all().map(|event| format!("{:?}", event.kind));
    assert!(kinds.any(|kind| kind.contains("Madstone")));
}
