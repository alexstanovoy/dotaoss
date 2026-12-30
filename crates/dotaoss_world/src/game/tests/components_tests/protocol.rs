use dotaoss_proto::{EventKind, Fixed, HeroId, Inflictor, ItemId, ServerMsg, SlotId, Target, Team};

use crate::game::{EventVisibility, wire_id};

use super::fixtures::*;

#[test]
fn mango_reports_actual_whole_mana_once_per_consumed_charge() {
    for deficit in [
        Fixed::ONE,
        Fixed::from_ratio(199, 2),
        Fixed::from_int(100),
        Fixed::from_int(500),
    ] {
        for explicit_self in [false, true] {
            let (mut world, hero) = fixture();
            put(&mut world, hero, 0, mango(3));
            let maximum = world.stats.get(hero).unwrap().max_mana;
            world.mana.get_mut(hero).unwrap().mana = maximum - deficit;
            let health = world.health.get(hero).unwrap().hp;
            let target = if explicit_self {
                Target::Unit(wire_id(hero))
            } else {
                Target::None
            };
            let mut events = Vec::new();

            assert!(world.use_item(hero, 0, target, &mut events));

            events.retain(|event| !matches!(event.kind(), EventKind::ItemUsed { .. }));

            let restored = deficit.min(Fixed::from_int(100));
            assert_eq!(
                world.mana.get(hero).unwrap().mana,
                maximum - deficit + restored
            );
            assert_eq!(world.health.get(hero).unwrap().hp, health);
            assert_eq!(held(&world, hero, 0).charges, 2);
            assert!(held(&world, hero, 0).touched);
            assert_eq!(events.len(), 1);
            assert_eq!(
                events[0].kind(),
                EventKind::Healed {
                    source: Some(wire_id(hero)),
                    target: wire_id(hero),
                    amount: 0,
                    mana: restored.to_int(),
                    inflictor: Some(Inflictor::Item(ItemId::MANGO)),
                }
            );
        }
    }
}

#[test]
fn subpoint_mango_restoration_consumes_without_a_zero_point_event() {
    for deficit in [
        Fixed::EPSILON,
        Fixed::from_ratio(1, 2),
        Fixed::ONE - Fixed::EPSILON,
    ] {
        let (mut world, hero) = fixture();
        put(&mut world, hero, 0, mango(1));
        let maximum = world.stats.get(hero).unwrap().max_mana;
        world.mana.get_mut(hero).unwrap().mana = maximum - deficit;
        let mut events = Vec::new();

        assert!(world.use_item(hero, 0, Target::None, &mut events));

        events.retain(|event| !matches!(event.kind(), EventKind::ItemUsed { .. }));

        assert_eq!(world.mana.get(hero).unwrap().mana, maximum);
        assert!(world.inventory.get(hero).unwrap().slots[0].is_none());
        assert!(events.is_empty());
    }
}

#[test]
fn mango_mana_event_uses_upstream_visibility_and_round_trips_on_the_wire() {
    for observed in [false, true] {
        let (mut world, hero) = fixture();
        put(&mut world, hero, 0, mango(1));
        if observed {
            let at = world.transform.get(hero).unwrap().pos;
            world.spawn_hero(Team::Dire, at, SlotId::of::<1>(), HeroId::SHADOW_FIEND);
        }
        world.settle();
        let mut events = Vec::new();

        assert!(world.use_item(hero, 0, Target::None, &mut events));

        events.retain(|event| !matches!(event.kind(), EventKind::ItemUsed { .. }));

        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].visible_to(),
            if observed {
                EventVisibility::Everyone
            } else {
                EventVisibility::OneTeam(Team::Radiant)
            }
        );
        let tick = dotaoss_proto::Tick::new(world.tick);
        let view = world.view(Team::Radiant);
        let message = ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
            tick,
            Team::Radiant,
            view,
            vec![events[0].kind()],
            Vec::new(),
        )));
        let encoded = dotaoss_proto::encode_frame_to_vec(&message).unwrap();
        let decoded: ServerMsg =
            dotaoss_proto::decode_payload(&encoded[dotaoss_proto::LEN_PREFIX..]).unwrap();
        assert_eq!(decoded, message);
    }
}

#[test]
fn mango_passive_regeneration_does_not_repeat_its_consumption_event() {
    let (mut world, hero) = fixture();
    put(&mut world, hero, 0, mango(3));
    world.transform.get_mut(hero).unwrap().pos = AWAY;
    let mut events = Vec::new();
    assert!(world.use_item(hero, 0, Target::None, &mut events));
    events.retain(|event| !matches!(event.kind(), EventKind::ItemUsed { .. }));
    assert_eq!(events.len(), 1);

    let later = world.step();

    assert!(
        !later
            .iter()
            .any(|event| matches!(event.kind(), EventKind::Healed { .. }))
    );
    assert_eq!(held(&world, hero, 0).charges, 2);
}

#[test]
fn modifier_state_cache_matches_full_recomputation_across_transitions() {
    use crate::game::{Modifier, Modifiers, OptTicks, has_break};
    use dotaoss_core::{ModFlags, ModifierKind, State};
    use dotaoss_proto::{AbilityId, EffectId, Fixed, Inflictor, Team, Vec2};

    let mut world = crate::game::World::new(&crate::KITS);
    let unit = world.spawn();
    let taunter = world.spawn();
    world.team.insert(unit, Team::Radiant);
    world.team.insert(taunter, Team::Dire);
    world.health.insert(
        unit,
        crate::game::Health {
            hp: Fixed::from_int(500),
        },
    );
    world.health.insert(
        taunter,
        crate::game::Health {
            hp: Fixed::from_int(500),
        },
    );
    world.modifiers.insert(unit, Modifiers::default());
    world.modifiers.insert(taunter, Modifiers::default());

    let assert_synced = |w: &crate::game::World| {
        let mods = w.modifiers.get(unit).expect("unit modifiers");
        let _ = w.is_debuff_immune(unit);
        let _ = w.unit_states(unit);
        let _ = w.public_unit_states(unit);
        let _ = has_break(mods);
    };

    assert_synced(&world);
    assert_eq!(world.unit_states(unit), State::NONE);
    assert!(!world.is_debuff_immune(unit));
    assert!(!world.has_forced_motion(unit));

    world.modifiers.put_raw(
        unit,
        Modifier::new(ModifierKind::Stunned, Some(taunter), None, Some(10)),
    );
    world.modifiers.put_raw(
        unit,
        Modifier::new(
            ModifierKind::Control {
                control: dotaoss_core::Control::Silence,
                effect: EffectId::SILENCED,
            },
            Some(taunter),
            None,
            Some(10),
        ),
    );
    world.modifiers.put_raw(
        unit,
        Modifier::new(ModifierKind::SilverEdgeBreak, Some(taunter), None, Some(10)),
    );
    assert_synced(&world);
    assert!(world.held(unit));
    assert!(world.silenced(unit));
    assert!(world.broken(unit));

    world.modifiers.put_raw(
        unit,
        Modifier::new(ModifierKind::SpellImmunity, Some(unit), None, Some(10)),
    );
    assert_synced(&world);
    assert!(world.is_debuff_immune(unit));
    assert!(!world.held(unit));
    assert!(!world.silenced(unit));
    assert!(!world.broken(unit));

    world.modifiers.put_raw(
        unit,
        Modifier::new(
            ModifierKind::Taunted {
                effect: EffectId::BERSERKERS_CALL,
            },
            Some(taunter),
            None,
            Some(10),
        ),
    );
    assert_synced(&world);
    assert!(world.taunted(unit));
    assert!(world.unit_states(unit).contains(State::TAUNTED));
    world
        .health
        .insert(taunter, crate::game::Health { hp: Fixed::ZERO });
    assert_synced(&world);
    assert!(!world.taunted(unit));
    assert!(!world.unit_states(unit).contains(State::TAUNTED));

    world.modifiers.remove(unit);
    world.modifiers.insert(unit, Modifiers::default());
    assert_synced(&world);
    assert!(!world.is_debuff_immune(unit));
    assert_eq!(world.unit_states(unit), State::NONE);

    world.modifiers.put_raw(
        unit,
        Modifier::from_delta(
            ModifierKind::state(EffectId::CLINKZ_WIND_WALK, ModFlags::NONE),
            Some(unit),
            None,
            Some(5),
        ),
    );
    assert!(!world.unit_states(unit).contains(State::INVISIBLE));
    if let Some(mods) = world.modifiers.get_mut(unit)
        && let ModifierKind::StatMod { flags, .. } = &mut mods[0].kind
    {
        *flags = flags.and(ModFlags::INVISIBLE).and(ModFlags::PHASED);
    }
    assert_synced(&world);
    assert!(
        world
            .unit_states(unit)
            .contains(State::INVISIBLE | State::PHASED)
    );
    if let Some(mods) = world.modifiers.get_mut_untracked(unit) {
        mods[0].ticks_left = OptTicks::some(0);
    }
    assert_synced(&world);
    assert_eq!(world.unit_states(unit), State::NONE);

    let push = crate::game::Push {
        source: taunter,
        inflictor: Inflictor::Ability(AbilityId::NYX_IMPALE),
        team: Team::Dire,
        aim: Vec2::from_ints(100, 0),
        speed: Fixed::from_int(300),
        clear: Vec2::ZERO,
        effect: None,
        phase: crate::game::PushPhase::Arc {
            from: Vec2::ZERO,
            started: 0,
            duration: 10,
            height: 300,
            tree_radius: 0,
            landing: None,
        },
        kind: crate::game::PushKind::Carry,
        began: 0,
        lasts: 10,
        landing_tree_radius: 0,
    };
    let push_states = push.states();
    assert!(!push_states.is_empty());
    world.push.insert(unit, push);
    assert!(world.has_forced_motion(unit));
    assert_eq!(world.unit_states(unit), push_states);
    assert_synced(&world);
    world.push.remove(unit);
    assert!(!world.has_forced_motion(unit));
    assert_eq!(world.unit_states(unit), State::NONE);
    assert_synced(&world);
}
