//! Contextual HUD replacements retain the appropriate ability bar for each side.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]
#![forbid(unsafe_code)]

mod parity_support;

use dotadem::Handle;
use dotaoss_core::NeutralAbility;
use dotaoss_proto::{AbilityId, EffectId, Inflictor, Team, UnitKind, WorldView};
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

#[test]
fn an_action_takes_the_button_of_a_granted_ability_that_dota_hides_meanwhile() {
    use AbilityId as A;
    let bar_without = |hidden: AbilityId| {
        let nyx = [A::BURROW, A::UNBURROW, A::VENDETTA];
        let mut demo = ability_demo(CLS_HERO_NYX, &nyx);
        let at = nyx.iter().position(|id| *id == hidden).unwrap();
        demo.abilities[at].hidden = true;
        bar(&convert_and_validate(demo.build()).team_snapshots[0][0])
    };
    assert_eq!(bar_without(A::BURROW), [A::UNBURROW, A::VENDETTA]);
    assert_eq!(bar_without(A::UNBURROW), [A::BURROW, A::VENDETTA]);
}

/// A creep of the jungle that stands by the Radiant hero, its first ability at entity 20 and
/// another at entity 21, which it does not hold.
fn idle_neutral(first: AbilityId, other: AbilityId) -> SyntheticMatch {
    let mut demo = SyntheticMatch::new(CLS_HERO_ANTIMAGE, CLS_HERO_LINA);
    for (index, ability) in [(20, first), (21, other)] {
        let name = demo.add_entity_name(dotaoss_core::ability_def(ability).unwrap().key);
        demo.abilities.push(AbilitySpec::new(index, name, 1));
    }
    let name = demo.add_unit_name("npc_dota_neutral_centaur_khan");
    let mut creep = NpcSpec::new(30, CLS_CREEP_NEUTRAL, TEAM_NEUTRAL, (150.0, 0.0));
    creep.unit_name_idx = Some(name);
    creep.ability = Some(Handle::new(20, 1).raw());
    demo.npcs.push(creep);
    demo
}

fn at_tick(server_tick: u32, ops: Vec<DeltaEnt>) -> ExtraTick {
    ExtraTick {
        server_tick,
        ops,
        msgs: Vec::new(),
    }
}

#[test]
fn a_neutral_that_stands_idle_shows_every_change_of_what_it_holds() {
    let (stomp, clap) = (
        NeutralAbility::WarStomp.id(),
        NeutralAbility::ThunderClap.id(),
    );
    let mut demo = idle_neutral(stomp, clap);
    demo.extra_ticks = vec![
        at_tick(3002, Vec::new()),
        at_tick(
            3004,
            vec![DeltaEnt::Update(20, vec![(&[2], Val::F32(10.0))])],
        ),
        at_tick(
            3006,
            vec![DeltaEnt::Update(20, vec![(&[2], Val::F32(0.0))])],
        ),
        at_tick(3008, Vec::new()),
        at_tick(
            3010,
            vec![DeltaEnt::Update(
                30,
                vec![(NPC_ABILITY, Val::U32(Handle::new(21, 1).raw()))],
            )],
        ),
    ];
    let held = |view: &WorldView| {
        let creep = view.units.iter().find(|unit| unit.id.index() == 30);
        let [held] = creep.unwrap().abilities[..] else {
            panic!("the creep holds one ability");
        };
        (held.id, held.cooldown_left().count())
    };
    let shown: Vec<_> = convert_and_validate(demo.build())
        .snapshots
        .iter()
        .map(held)
        .collect();
    let (ready, other) = ((stomp, 0), (clap, 0));
    assert_eq!(
        shown,
        [ready, ready, (stomp, 300), ready, ready, other, other]
    );
}

#[test]
fn an_effect_is_told_as_of_what_its_ability_is_now() {
    let (stomp, clap) = (
        NeutralAbility::WarStomp.id(),
        NeutralAbility::ThunderClap.id(),
    );
    let mut demo = idle_neutral(stomp, clap);
    let class = demo.add_modifier_name("modifier_stunned");
    demo.modifiers.push(ModSpec {
        parent_handle: Handle::new(10, 1).raw(),
        index: 1,
        serial_num: 1,
        modifier_class: class,
        ability_level: 1,
        creation_time: 99.9,
        duration: 5.0,
        caster_handle: Some(Handle::new(30, 1).raw()),
        ability_handle: Some(Handle::new(20, 1).raw()),
    });
    demo.extra_ticks = vec![
        at_tick(3002, Vec::new()),
        at_tick(
            3004,
            vec![DeltaEnt::Update(20, vec![(&[0, 0], Val::I32(1))])],
        ),
    ];
    let laid_by = |view: &WorldView| {
        let hero = view.units.iter().find(|unit| unit.id.index() == 10);
        let mut effects = hero.unwrap().effects.iter();
        let stun = effects.find(|worn| worn.id == EffectId::STUNNED);
        stun.unwrap().inflictor.unwrap()
    };
    let shown: Vec<_> = convert_and_validate(demo.build())
        .snapshots
        .iter()
        .map(laid_by)
        .collect();
    let [stomp, clap] = [stomp, clap].map(Inflictor::Ability);
    assert_eq!(shown, [stomp, stomp, clap, clap]);
}
