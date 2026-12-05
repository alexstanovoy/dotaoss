use bota_proto::{
    AbilityId, AbilitySlot, Angle, Cheat, EntityId, EventKind, Fixed, FlightEnd, HeroId, Inflictor,
    ItemId, ItemSlot, Order, ServerMsg, Target, Team, UnitKind, Vec2,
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

#[test]
fn arena_is_told_at_its_cast_point_with_its_authored_radius() {
    let mut game = caster_room(HeroId::MARS);
    let center = Vec2::from_ints(7800, 7500);
    cast(&mut game, AbilityId::ARENA_OF_BLOOD, Target::Pos(center));
    game.step_idle(6);
    let zone = game
        .seat_view(0)
        .ground_zones
        .iter()
        .find(|zone| zone.ability == AbilityId::ARENA_OF_BLOOD)
        .expect("Arena of Blood has a published ring");
    assert_eq!(
        (zone.center, zone.radius, zone.remaining_ticks),
        (center, 550, 165)
    );
    // The 0.1 s formation is three beats, separate from the arena's active life.
    assert_eq!(zone.formation_ticks, 3);
    assert!(
        game.seat_view(1)
            .ground_zones
            .iter()
            .all(|zone| zone.ability != AbilityId::ARENA_OF_BLOOD)
    );
}

#[test]
fn linear_skillshots_publish_stable_flights_at_their_authored_paces() {
    for (hero, ability, cast_ticks, speed) in [
        (HeroId::MARS, AbilityId::MARS_SPEAR, 8, 1400),
        (HeroId::MIRANA, AbilityId::SACRED_ARROW, 15, 900),
        (HeroId::PUDGE, AbilityId::MEAT_HOOK, 9, 1600),
    ] {
        let mut game = caster_room(hero);
        let aim = Vec2::from_ints(7800, 7500);
        cast(&mut game, ability, Target::Pos(aim));
        game.step_idle(cast_ticks);
        let launch = game.sessions[0]
            .recent_events()
            .iter()
            .find_map(|event| match event.kind {
                EventKind::ProjectileLaunched {
                    missile,
                    inflictor: Some(Inflictor::Ability(id)),
                    speed: pace,
                    facing,
                    ..
                } if id == ability => Some((missile, pace, facing)),
                _ => None,
            })
            .expect("the skillshot publishes its launch");
        assert_eq!(
            (launch.1, launch.2),
            (Fixed::from_int(speed), Angle::default())
        );
        let projectile = *game
            .seat_view(0)
            .projectile(launch.0)
            .expect("the skillshot has a published body");
        assert_eq!(projectile.inflictor, Some(Inflictor::Ability(ability)));
        assert_eq!(projectile.team, Team::Radiant);
        assert!(
            !game
                .seat_view(1)
                .projectiles
                .iter()
                .any(|shot| shot.inflictor == projectile.inflictor)
        );
        assert!(!projectile.homing);
        assert_eq!(projectile.target, None);
        assert_eq!(projectile.pos.y, aim.y);
        game.step_idle(1);
        let continued = game
            .seat_view(0)
            .projectile(projectile.id)
            .expect("the flight retains its id");
        assert_eq!(
            continued.pos - projectile.pos,
            Vec2 {
                x: bota_core::per_tick(Fixed::from_int(speed)),
                y: Fixed::ZERO
            }
        );
        for _ in 0..150 {
            if game.seat_view(0).projectile(projectile.id).is_none() {
                break;
            }
            game.step_idle(1);
        }
        assert!(game.seat_view(0).projectile(projectile.id).is_none());
        assert_eq!(game.sessions[0].recent_events().iter().filter(|event| matches!(event.kind,
            EventKind::ProjectileEnded { missile, target: None, reason: FlightEnd::Expired, .. } if missile == projectile.id)).count(), 1);
    }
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
fn wards_have_their_exact_summoner_and_cast_identity() {
    let mut game = caster_room(HeroId::SHADOW_SHAMAN);
    let ability = AbilityId::MASS_SERPENT_WARD;
    let cause = Some(Inflictor::Ability(ability));
    cast(&mut game, ability, Target::Pos(Vec2::from_ints(7800, 7500)));
    for _ in 0..30 {
        if game
            .seat_view(0)
            .units
            .iter()
            .any(|unit| unit.summoned_by == cause)
        {
            break;
        }
        game.step_idle(1);
    }
    let caster = game.sessions[0].own_hero().unwrap().id;
    let summoned: Vec<_> = game
        .seat_view(0)
        .units
        .iter()
        .filter(|unit| unit.summoned_by == cause)
        .collect();
    // Build 6997 Mass Serpent Ward: ward_count = 10.
    assert_eq!(summoned.len(), 10);
    for ward in summoned {
        assert_eq!(ward.kind, UnitKind::WardCombat);
        assert!(game.sessions[0].recent_events().iter().any(|event| matches!(&event.kind,
            EventKind::UnitSpawned { unit, source, inflictor, at, audience: None, .. }
            if *unit == ward.id && source.as_deref() == Some(&caster) && *inflictor == cause && *at == ward.pos)));
    }
    let replay = replay_events(&mut game);
    assert_eq!(
        replay[0]
            .0
            .iter()
            .filter(|event| matches!(event,
        EventKind::UnitSpawned { inflictor, .. } if *inflictor == cause))
            .count(),
        10
    );
    assert!(replay[1].0.iter().all(|event| !matches!(
        event,
        EventKind::UnitSpawned {
            kind: UnitKind::WardCombat,
            ..
        }
    )));
}

#[test]
fn a_fogged_death_announces_the_kill_without_giving_the_pose() {
    let mut game = caster_room(HeroId::MARS);
    let hero = game.sessions[0].own_hero().unwrap();
    let (id, at, facing) = (hero.id, hero.pos, hero.facing);
    game.cheat(0, Cheat::Suicide);
    assert!(
        game.sessions[0]
            .recent_events()
            .iter()
            .any(|e| matches!(e.kind,
        EventKind::UnitDeathPose { unit, at: place, facing: angle, audience: None } if
        (unit, place, angle) == (id, at, facing)))
    );
    assert!(
        game.sessions[1]
            .recent_events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::Died { .. }))
    );
    assert!(
        game.sessions[1]
            .recent_events()
            .iter()
            .all(|e| !matches!(e.kind, EventKind::UnitDeathPose { .. }))
    );
    game.cheat(0, Cheat::Respawn);
    let hero = game.sessions[0].own_hero().unwrap();
    let (alive_id, spawn_at) = (hero.id, hero.pos);
    assert!(
        game.sessions[0]
            .recent_events()
            .iter()
            .any(|e| matches!(e.kind,
        EventKind::UnitRespawned { unit, at, facing, audience: None } if
        (unit, at, facing) == (alive_id, spawn_at, Angle::default())))
    );
    let replay = replay_events(&mut game);
    assert!(replay[0].0.iter().any(|e| matches!(
        e,
        EventKind::UnitSpawned {
            hero: Some(HeroId::MARS),
            ..
        }
    )));
    assert!(replay[0].0.iter().any(|e| matches!(e,
        EventKind::UnitDeathPose { at: place, facing: angle, audience: None, .. } if (*place, *angle) == (at, facing))));
    assert!(replay[0].0.iter().any(|e| matches!(e,
        EventKind::UnitRespawned { at, facing, audience: None, .. } if (*at, *facing) == (spawn_at, Angle::default()))));
    assert!(
        replay[1]
            .0
            .iter()
            .any(|e| matches!(e, EventKind::Died { .. }))
    );
    assert!(replay[1].0.iter().all(|e| !matches!(
        e,
        EventKind::UnitSpawned {
            hero: Some(HeroId::MARS),
            ..
        } | EventKind::UnitDeathPose { .. }
            | EventKind::UnitRespawned { .. }
    )));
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

#[test]
fn powershot_publishes_the_whole_flight_after_the_channel() {
    let mut game = caster_room(HeroId::WINDRUNNER);
    let from = Vec2::from_ints(7500, 7500);
    let ability = AbilityId::POWERSHOT;
    cast(&mut game, ability, Target::Pos(Vec2::from_ints(7800, 7500)));
    // Build 6997 Powershot: 1 s channel, 3000 speed and 3000 range.
    game.step_idle(30);
    let flight = game.sessions[0]
        .recent_events()
        .iter()
        .find_map(|event| match event.kind {
            EventKind::ProjectileLaunched {
                missile,
                inflictor: Some(Inflictor::Ability(AbilityId::POWERSHOT)),
                from,
                speed,
                facing,
                ..
            } => Some((missile, from, speed, facing)),
            _ => None,
        })
        .expect("Powershot launches a flight at the end of its channel");
    assert_eq!(
        (flight.1, flight.2, flight.3),
        (from, Fixed::from_int(3000), Angle::default())
    );
    game.step_idle(30);
    assert!(game.seat_view(0).projectile(flight.0).is_none());
    let end = from + Vec2::from_ints(3000, 0);
    assert!(
        game.sessions[0]
            .recent_events()
            .iter()
            .any(|e| matches!(e.kind,
        EventKind::ProjectileEnded { missile, at, target: None, reason: FlightEnd::Expired, .. }
        if missile == flight.0 && at == end))
    );
}

#[test]
fn blink_disjoints_a_ranged_attack_at_its_last_airborne_position() {
    let mut game = caster_room(HeroId::DROW_RANGER);
    let axe_at = Vec2::from_ints(8000, 7500);
    game.cheat(
        1,
        Cheat::Item {
            item: ItemId::BLINK_DAGGER,
        },
    );
    game.cheat(1, Cheat::Teleport { at: axe_at });
    let defender = game.local.hero_of(1).unwrap();
    let target = game.handle_of(0, defender).unwrap();
    let drow = game.handle_of(1, game.local.hero_of(0).unwrap()).unwrap();
    let axe_id = game.handle_of(1, defender).unwrap();
    game.step_orders(&[(
        0,
        None,
        Order::Attack {
            target: Target::Unit(target),
        },
    )]);
    let shot = (0..30)
        .find_map(|_| {
            let missile = game
                .seat_view(1)
                .projectiles
                .iter()
                .find(|shot| {
                    shot.source == Some(drow)
                        && shot.target == Some(axe_id)
                        && shot.inflictor.is_none()
                })
                .copied();
            if missile.is_none() {
                game.step_idle(1);
            }
            missile
        })
        .expect("Drow's attack is in flight across the gap");
    let axe = game.sessions[1].own_hero().unwrap();
    let (id, hp) = (axe.id, axe.hp);
    let blink = axe
        .items
        .iter()
        .position(|row| row.is_some_and(|item| item.id == ItemId::BLINK_DAGGER))
        .unwrap();
    let aim = bota_core::point_ahead(axe.pos, axe.facing, Fixed::from_int(300));
    let order = Order::Use {
        slot: ItemSlot(blink as u8),
        target: Target::Pos(aim),
    };
    assert_eq!(game.server_admission(1, None, order), Ok(()));
    game.step_orders(&[(1, None, order)]);
    assert_eq!(game.sessions[1].own_hero().unwrap().pos, aim);
    assert_eq!(game.sessions[1].own_hero().unwrap().hp, hp);
    assert!(game.seat_view(1).projectile(shot.id).is_none());
    let delivered = |event: &EventKind| {
        matches!(event,
        EventKind::ProjectileEnded { at, reason: FlightEnd::Disjointed, audience: None, .. }
        if *at == shot.pos)
    };
    assert!(game.sessions[1].recent_events().iter().any(|event| delivered(&event.kind)
        && matches!(event.kind, EventKind::ProjectileEnded { missile, target: Some(unit), .. } if (missile, unit) == (shot.id, id))));
    let replay = replay_events(&mut game);
    assert_eq!(replay[1].0.iter().filter(|e| delivered(e)).count(), 1);
}
