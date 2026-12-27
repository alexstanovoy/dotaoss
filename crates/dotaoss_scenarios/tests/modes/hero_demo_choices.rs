//! The demo's Scepter and Shard buttons for a hero that has to choose what they do.

use dotaoss_client_sdk::hero_demo::{AddonEffect, DemoState, hero_demo_cheats};
use dotaoss_core::DEMO_ID;
use dotaoss_proto::{HeroId, RulePreset};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// Presses the button of the stock addon that adds `item` to the selected hero, and returns
/// whether he holds the upgrade then.
fn upgraded_by(hero: HeroId, event: &str, item: &str) -> bool {
    let (mut s, [seat]) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .seats([Seat::rad(hero).level(25)])
        .build();
    let words = |list: &[&str]| -> Vec<String> { list.iter().map(|&w| w.to_owned()).collect() };
    let calls = words(&["EntIndexToHScript", "FindModifierByName", "AddItemByName"]);
    let strings = words(&[item]);
    let button = AddonEffect {
        event,
        calls: &calls,
        strings: &strings,
        constants: &[],
        other_team: None,
        argument: None,
    };
    let state = DemoState {
        cheats: s.view_of(seat).cheats.expect("a demo tells its switches"),
        night: false,
        invulnerable: false,
        hero_at: s.view(seat).pos,
    };
    let cheats = hero_demo_cheats(&button, &state);
    assert!(!cheats.is_empty(), "the button does something");
    for cheat in cheats {
        s.hero(seat).cheat(cheat);
    }
    s.advance(500.ms());
    let player = s.player(seat);
    match event {
        "ScepterHero" => player.has_scepter_blessing(),
        _ => player.has_shard(),
    }
}

#[test]
#[ignore = "pv3 RED: the demo's Scepter and Shard buttons give Invoker the upgrades before he has chosen (live: both items wait in his bag under modifier_item_aghanims_*_wait_for_upgrade_selected and HasScepter is false; dotaoss: both at once)"]
fn the_demos_aghanim_buttons_leave_invoker_his_choice() {
    let buttons = [
        ("ScepterHero", "item_ultimate_scepter_2"),
        ("ShardHero", "item_aghanims_shard"),
    ];
    let given = |hero| buttons.map(|(event, item)| upgraded_by(hero, event, item));
    // Control: Sven, who has nothing to choose, has both at once.
    assert_eq!(given(HeroId::SVEN), [true, true]);
    assert_eq!(given(HeroId::INVOKER), [false, false]);
}
