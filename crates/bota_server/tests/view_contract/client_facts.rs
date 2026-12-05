use bota_proto::{
    AbilityId, AbilitySlot, Angle, Cheat, EntityId, EventKind, HeroId, Order, ServerMsg, Target,
    Team, Vec2,
};
use bota_replay::project::TeamProjector;

use crate::harness::{ContractHarness, MAP0, config_for, pick};

fn caster_room(hero: HeroId) -> ContractHarness {
    let mut game = ContractHarness::new_recorded(config_for(
        MAP0,
        vec![
            pick(0, Team::Radiant, hero),
            pick(1, Team::Dire, HeroId::AXE),
        ],
        true,
    ));
    game.cheat(0, Cheat::CreepSpawning { on: false });
    game.cheat(
        0,
        Cheat::Teleport {
            at: Vec2::from_ints(7500, 7500),
        },
    );
    game.cheat(
        1,
        Cheat::Teleport {
            at: Vec2::from_ints(10300, 8500),
        },
    );
    game.cheat(0, Cheat::Levels { count: 5 });
    // Every aim of these tests lies due east. The caster starts already facing it, so that a
    // timing under test is the ability's own, not also the turn from the spawn's heading.
    let caster = game.local.hero_of(0).expect("the caster stands");
    game.local
        .world_mut()
        .transform
        .get_mut(caster)
        .expect("the caster has a body")
        .facing = Angle::default();
    // One beat for the seats' views to show it.
    game.step_idle(1);
    game
}

fn cast(game: &mut ContractHarness, ability: AbilityId, target: Target) {
    let slot = game.sessions[0]
        .own_hero()
        .unwrap()
        .abilities
        .iter()
        .position(|row| row.id == ability)
        .unwrap();
    game.cheat(0, Cheat::LearnAbility { slot: slot as u8 });
    let order = Order::Cast {
        slot: AbilitySlot(slot as u8),
        target,
    };
    assert_eq!(game.server_admission(0, None, order), Ok(()));
    game.step_orders(&[(0, None, order)]);
}

fn replay_events(game: &mut ContractHarness) -> [(Vec<EventKind>, TeamProjector); 2] {
    let records = game.local.take_records();
    [Team::Radiant, Team::Dire].map(|team| {
        let mut projector = TeamProjector::new(team);
        let events = records
            .iter()
            .filter_map(|record| match projector.project_record(record) {
                Some(ServerMsg::Events { events, .. }) => Some(events),
                _ => None,
            })
            .flatten()
            .collect();
        (events, projector)
    })
}

fn cast_geometry(
    events: impl IntoIterator<Item = EventKind>,
    ability: AbilityId,
) -> (Option<Vec2>, Option<EntityId>, Option<Angle>, Option<u8>) {
    events
        .into_iter()
        .find_map(|event| match event {
            EventKind::AbilityCast {
                ability: id,
                point,
                target,
                facing,
                level,
                audience: None,
                ..
            } if id == ability => Some((point, target.map(|target| *target), facing, level)),
            _ => None,
        })
        .expect("the visible caster's cast")
}

#[test]
fn cast_geometry_uses_the_same_fog_permissions_live_and_in_replay() {
    let ability = AbilityId::ARENA_OF_BLOOD;
    let mut game = caster_room(HeroId::MARS);
    let origin = Vec2::from_ints(7500, 7500);
    let aim = Vec2::from_ints(7800, 7500);
    // Let Dire see Mars face east and cast while the command point is in fog.
    game.local
        .world_mut()
        .add_fow_viewer(Team::Dire, origin, 96, 30);
    game.step_idle(1);
    cast(&mut game, ability, Target::Pos(aim));
    game.step_idle(6);
    let expected = [
        (Some(aim), None, Some(Angle::default()), Some(1)),
        (None, None, Some(Angle::default()), None),
    ];
    let replay = replay_events(&mut game);
    for (seat, expect) in expected.into_iter().enumerate() {
        let live = game.sessions[seat]
            .recent_events()
            .iter()
            .map(|e| e.kind.clone());
        assert_eq!(cast_geometry(live, ability), expect);
        assert_eq!(cast_geometry(replay[seat].0.clone(), ability), expect);
    }
}

#[test]
fn a_unit_cast_identifies_its_target_to_the_casting_team() {
    let ability = AbilityId::CORROSIVE_HAZE;
    let mut game = caster_room(HeroId::SLARDAR);
    game.cheat(
        1,
        Cheat::Teleport {
            at: Vec2::from_ints(7950, 7500),
        },
    );
    let defender = game.local.hero_of(1).unwrap();
    let target = game.handle_of(0, defender).unwrap();
    cast(&mut game, ability, Target::Unit(target));
    // Build 6997 Corrosive Haze cast point is 0.3 s.
    game.step_idle(9);
    let expected = [
        (None, Some(target), Some(Angle::default()), Some(1)),
        (None, None, Some(Angle::default()), None),
    ];
    let replay = replay_events(&mut game);
    for (seat, expect) in expected.into_iter().enumerate() {
        let live = game.sessions[seat]
            .recent_events()
            .iter()
            .map(|e| e.kind.clone());
        assert_eq!(cast_geometry(live, ability), expect);
        let (events, projector) = &replay[seat];
        let target = expect.1.map(|_| {
            projector
                .remapped_id(bota_server::game::wire_id(defender))
                .unwrap()
        });
        assert_eq!(
            cast_geometry(events.clone(), ability),
            (expect.0, target, expect.2, expect.3)
        );
    }
}
