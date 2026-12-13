//! Internal representations preserve the public wire kind and existing dealer policy.

use crate::game::{Event, EventVisibility};
use dotaoss_proto::{EntityId, EventKind, ItemId, Team, Vec2};

#[test]
fn item_fact_preserves_its_public_point_and_source_audience() {
    let caster = EntityId {
        idx: 7,
        generation: 1,
    };
    let at = Vec2::from_ints(1500, 1000);
    let target = EntityId {
        idx: 9,
        generation: 1,
    };
    let fact = Event::ItemUsed {
        caster: Some(caster),
        item: ItemId::HEALING_SALVE,
        at: Some(at),
        target: Some(target),
        visible_to: EventVisibility::Everyone,
        point_told_to: EventVisibility::Everyone,
        target_told_to: EventVisibility::OneTeam(Team::Radiant),
        source_told_to: EventVisibility::OneTeam(Team::Radiant),
    };
    for (viewer, source, seen_target) in [
        (None, Some(caster), Some(target)),
        (Some(Team::Radiant), Some(caster), Some(target)),
        (Some(Team::Dire), None, None),
    ] {
        assert_eq!(
            crate::game::perspective::visible_events(std::slice::from_ref(&fact), viewer),
            vec![EventKind::ItemUsed {
                caster: source,
                item: ItemId::HEALING_SALVE,
                at: Some(at),
                target: seen_target,
            }]
        );
    }
}

#[test]
fn ordinary_facts_keep_their_wire_kind_and_team_audience() {
    let kind = EventKind::LevelUp {
        unit: EntityId {
            idx: 7,
            generation: 1,
        },
        level: 2,
    };
    let fact = Event::Fact {
        kind: kind.clone(),
        visible_to: EventVisibility::OneTeam(Team::Radiant),
        gold_hidden_from: None,
        source_told_to: EventVisibility::Everyone,
    };
    for viewer in [None, Some(Team::Radiant)] {
        assert_eq!(
            crate::game::perspective::visible_events(std::slice::from_ref(&fact), viewer),
            vec![kind.clone()]
        );
    }
    assert!(crate::game::perspective::visible_events(&[fact], Some(Team::Dire)).is_empty());
}

#[test]
fn unseen_enemy_ability_cast_is_withheld_from_opposing_side() {
    let caster = EntityId {
        idx: 11,
        generation: 1,
    };
    let cast_fact = Event::Fact {
        kind: EventKind::AbilityCast {
            caster,
            ability: dotaoss_proto::AbilityId::MEAT_HOOK,
            point: None,
            target: None,
            facing: None,
            level: None,
            audience: None,
        },
        visible_to: EventVisibility::Everyone,
        gold_hidden_from: None,
        source_told_to: EventVisibility::OneTeam(Team::Radiant),
    };
    assert_eq!(
        crate::game::perspective::visible_events(std::slice::from_ref(&cast_fact), None).len(),
        1
    );
    assert_eq!(
        crate::game::perspective::visible_events(
            std::slice::from_ref(&cast_fact),
            Some(Team::Radiant)
        )
        .len(),
        1
    );
    assert!(
        crate::game::perspective::visible_events(&[cast_fact], Some(Team::Dire)).is_empty(),
        "AbilityCast whose caster is hidden from the viewing team must be withheld"
    );
}

#[test]
fn event_batch_clamping_keeps_higher_priority_facts_in_chronological_order() {
    let unit = EntityId {
        idx: 11,
        generation: 1,
    };
    let attack = |idx| EventKind::AttackLaunched {
        attacker: EntityId { idx, generation: 1 },
        target: Some(unit),
    };
    let hero_died = EventKind::Died {
        credited_hero: Some(Box::new(unit)),
        unit,
        killer: None,
        denied: false,
        gold: 0,
        bounty: Some(250),
        assists: 0,
        awards: None,
        bounty_gross: None,
    };
    let bought = EventKind::ItemBought {
        slot: dotaoss_proto::SlotId(0),
        item: ItemId::BLINK_DAGGER,
    };
    let building = EventKind::StructureDestroyed {
        unit,
        team: Team::Dire,
        kind: dotaoss_proto::UnitKind::Tower,
        lane: Some(1),
        tier: Some(2),
        ranged: None,
    };
    let mut batch = vec![
        attack(1),
        hero_died.clone(),
        attack(2),
        bought.clone(),
        attack(3),
        building.clone(),
        attack(4),
    ];
    crate::game::perspective::clamp_event_batch_to(&mut batch, 4);
    assert_eq!(batch, vec![attack(1), hero_died, bought, building]);
}

#[test]
fn own_unit_wearing_enemy_vision_grant_withholds_grant_from_own_view() {
    let mut world = crate::game::World::new();
    let rad = crate::game::tests::support::seated_hero(
        &mut world,
        Vec2::from_ints(5000, 5000),
        dotaoss_proto::HeroId::PUDGE,
    );
    world.settle();
    world.stats.get_mut(rad).unwrap().vision_grant =
        Some((Team::Dire, dotaoss_proto::Fixed::from_int(400)));
    let view = world.view(Team::Radiant);
    assert_eq!(dotaoss_client::validate_snapshot(&view), Ok(()));
    assert!(
        view.units.iter().all(|u| u.vision_grant.is_none()),
        "enemy vision_grant on allied unit must be withheld from Radiant's view"
    );
}
