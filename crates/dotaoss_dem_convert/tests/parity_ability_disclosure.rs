//! Contextual HUD replacements retain the appropriate ability bar for each side.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]
#![forbid(unsafe_code)]

mod parity_support;

use dotadem::Handle;
use dotaoss_proto::{AbilityId, Team, UnitKind, WorldView};
use parity_support::*;

fn ability_demo(class: u32, abilities: &[AbilityId]) -> SyntheticMatch {
    let mut demo = SyntheticMatch::new(class, CLS_HERO_LINA);
    demo.dire_hero.pos = (300.0, 0.0);
    for (offset, ability) in (20..).zip(abilities) {
        let key = dotaoss_core::ability_def(*ability).unwrap().key;
        let name = demo.add_entity_name(key);
        demo.abilities.push(AbilitySpec::new(offset, name, 1));
        demo.rad_hero.abilities.push(Handle::new(offset, 1).raw());
    }
    demo
}

fn bar(view: &WorldView) -> Vec<AbilityId> {
    view.units
        .iter()
        .find(|unit| unit.kind == UnitKind::Hero && unit.team == Team::Radiant)
        .unwrap()
        .abilities
        .iter()
        .map(|ability| ability.id)
        .collect()
}

#[test]
fn largo_shows_songs_to_allies_and_base_spells_to_opponents() {
    use AbilityId as A;
    let demo = ability_demo(
        CLS_HERO_LARGO,
        &[
            A::CATCHY_LICK,
            A::FROGSTOMP,
            A::CROAK_OF_GENIUS,
            A::AMPHIBIAN_RHAPSODY,
            A::LARGO_SONG_FIGHT_SONG,
            A::LARGO_SONG_DOUBLE_TIME,
            A::LARGO_SONG_GOOD_VIBRATIONS,
        ],
    );
    let replay = convert_and_validate(demo.build());

    assert_eq!(
        bar(&replay.team_snapshots[0][0]),
        [
            A::LARGO_SONG_FIGHT_SONG,
            A::LARGO_SONG_DOUBLE_TIME,
            A::LARGO_SONG_GOOD_VIBRATIONS,
            A::AMPHIBIAN_RHAPSODY,
        ]
    );
    assert_eq!(
        bar(&replay.team_snapshots[1][0]),
        [
            A::CATCHY_LICK,
            A::FROGSTOMP,
            A::CROAK_OF_GENIUS,
            A::AMPHIBIAN_RHAPSODY,
        ]
    );
}

#[test]
fn chakrams_return_action_does_not_replace_the_enemy_bar_slot() {
    use AbilityId as A;
    let demo = ability_demo(CLS_HERO_SHREDDER, &[A::CHAKRAM, A::RETURN_CHAKRAM]);
    let replay = convert_and_validate(demo.build());

    assert_eq!(bar(&replay.team_snapshots[0][0]), [A::RETURN_CHAKRAM]);
    assert_eq!(bar(&replay.team_snapshots[1][0]), [A::CHAKRAM]);
}

#[test]
fn nyx_assassins_scepter_button_is_absent_from_the_enemy_bar() {
    use AbilityId as A;
    let demo = ability_demo(CLS_HERO_NYX, &[A::BURROW, A::UNBURROW, A::VENDETTA]);
    let replay = convert_and_validate(demo.build());

    assert!(bar(&replay.team_snapshots[0][0]).contains(&A::UNBURROW));
    assert_eq!(bar(&replay.team_snapshots[1][0]), [A::VENDETTA]);
}
