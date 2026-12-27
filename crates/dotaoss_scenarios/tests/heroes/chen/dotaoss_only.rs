//! What the client is told about Chen: a persuaded creep's bar and the reach of his casts.

use dotaoss_core::NeutralKind;
use dotaoss_scenarios::helpers::prelude::*;

use super::{me, persuade};

#[test]
#[ignore = "pv3 RED: a persuaded creep's bar lacks the Neutral Upgrade passive: live [War Stomp, Neutral Upgrade, Anoint], dotaoss [War Stomp, Anoint]"]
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

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 1000 with an Aether Lens, dotaoss 800"]
fn penitence_reach_includes_an_aether_lens() {
    let (mut s, [chen]) = arena_of([me().level(10).learn(Ab::PENITENCE, 1)]);
    assert_eq!(s.view(chen).ability(Ab::PENITENCE).range(), Some(800));
    s.hero(chen).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(chen).ability(Ab::PENITENCE).range(), Some(1000));
}
