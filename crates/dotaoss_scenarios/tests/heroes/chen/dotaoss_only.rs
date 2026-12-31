//! What the client is told about Chen: a persuaded creep's bar and the reach of his casts.

use dotaoss_core::NeutralKind;
use dotaoss_scenarios::helpers::prelude::*;

use super::{me, persuade};

#[test]
fn persuaded_creep_shows_its_neutral_upgrade() {
    let (mut s, [chen]) = arena_of([me().level(10).learn(Ab::HOLY_PERSUASION, 4).passive()]);
    let creep = s.spawn_demo_neutral_at(chen, NeutralKind::CentaurKhan, arena_east(300));
    assert!(
        s.view(chen)
            .visible_abilities()
            .any(|a| a.id == Ab::HOLY_PERSUASION)
    );
    persuade(&mut s, chen, creep);
    let shown = s.unit_view(creep);
    let keys: Vec<_> = shown
        .visible_abilities()
        .map(|a| a.id.key().unwrap_or_default())
        .collect();
    assert_eq!(
        keys,
        ["centaur_khan_war_stomp", "neutral_upgrade", "chen_anoint"]
    );
}

/// Read off live Dota with `GetAbilityByIndex`: the fourth slot of a convert is kept for Anoint, with
/// an empty slot before it on a creep of two abilities. Four abilities leave it the fifth.
#[test]
fn anoint_stands_in_the_fourth_slot_or_behind_four_abilities() {
    for (kind, slot) in [
        (NeutralKind::CentaurKhan, 3),
        (NeutralKind::MudGolem, 3),
        (NeutralKind::ForestTrollHighPriest, 4),
    ] {
        let (mut s, [chen]) = arena_of([me().level(10).learn(Ab::HOLY_PERSUASION, 4).passive()]);
        let creep = s.spawn_demo_neutral_at(chen, kind, arena_east(300));
        let stands = |s: &TestServer, id| {
            let shown = s.unit_view(creep);
            shown.abilities.iter().position(|a| a.id == id)
        };
        persuade(&mut s, chen, creep);
        assert_eq!(stands(&s, Ab::ANOINT), Some(slot), "{kind:?}");

        // Martyrdom takes the button of the creep that is Anointed.
        s.unit(creep).cast(Ab::ANOINT);
        s.advance(200.ms());
        assert_eq!(stands(&s, Ab::ANOINT), None, "{kind:?}");
        assert_eq!(stands(&s, Ab::MARTYRDOM), Some(slot), "{kind:?}");
    }
}

/// The Zealot that Chen starts with has no ability of its own, so three empty slots stand before it.
#[test]
fn the_first_zealot_has_martyrdom_in_the_fourth_slot() {
    let (mut s, [chen]) = arena_of([me().level(1).passive()]);
    s.advance(100.ms());
    let martyrdom = |id| id == Ab::MARTYRDOM;
    let zealot = s.require_unit(chen, |u| u.abilities.iter().any(|a| martyrdom(a.id)));
    let shown = s.unit_view(zealot);
    let stands = shown.abilities.iter().position(|a| martyrdom(a.id));
    assert_eq!(stands, Some(3));
}

#[test]
fn penitence_reach_includes_an_aether_lens() {
    let (mut s, [chen]) = arena_of([me().level(10).learn(Ab::PENITENCE, 1)]);
    assert_eq!(s.view(chen).ability(Ab::PENITENCE).range(), Some(800));
    s.hero(chen).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(chen).ability(Ab::PENITENCE).range(), Some(1000));
}
