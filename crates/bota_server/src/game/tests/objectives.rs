//! Internal pathing/aggro invariants for map objectives.

use bota_core::{NeutralKind, WATCHER, map_of, rules};
use bota_proto::{HeroId, MapId, Pick, SlotId, Team, UnitKind, Vec2};

use crate::game::{Entity, World};

use super::support::*;

/// The unit of a kind standing at a spot.
fn the(world: &World, kind: UnitKind, at: Vec2) -> Entity {
    world
        .entities
        .iter()
        .find(|&entity| {
            world.kind.get(entity) == Some(&kind)
                && world.transform.get(entity).is_some_and(|t| t.pos == at)
        })
        .expect("it stands there")
}

fn watcher_path_match(map: MapId, preset: bota_proto::RulePreset) -> World {
    let mut cfg = config_with_rules(map, preset);
    cfg.rules.objectives = bota_core::SIMULATED_OBJECTIVES;
    cfg.picks = vec![Pick {
        slot: SlotId(0),
        team: Team::Radiant,
        hero: HeroId::SHADOW_FIEND,
    }];
    let mut world = World::for_match(&cfg, cfg.rng());
    world.clock_shift.game = world.schedule().horn;
    world
}

/// What is walked through is said by its kind: a Watcher stripped of its hull's size is still a
/// body and an obstacle, the Shrine beside it neither.
#[test]
fn a_hull_of_no_size_is_no_walkable_ground() {
    let mut world = watcher_path_match(MapId(0), bota_proto::RulePreset::Default);
    let map = map_of(MapId(0));
    let watcher = the(&world, UnitKind::Watcher, map.watchers[9]);
    let shrine = the(&world, UnitKind::Shrine, map.shrines[0]);
    world.hull.get_mut(watcher).expect("a hull").collision = bota_proto::Fixed::ZERO;
    world.lay_passability();
    world.lay_bodies();
    let is_body = |world: &World, unit: Entity| {
        let at = world.transform.get(unit).expect("standing").pos;
        let mut found = false;
        world
            .bodies
            .near(at, rules::units(1), |body| found |= body.entity == unit);
        found
    };
    assert!(is_body(&world, watcher), "a Watcher of no size is a body");
    assert!(!is_body(&world, shrine), "the Shrine is no body");
    assert!(!world.walked_through(watcher));
    assert!(world.walked_through(shrine));
}

#[test]
fn objectives_block_path_planning_after_spawn_on_both_maps() {
    for preset in [
        bota_proto::RulePreset::Default,
        bota_proto::RulePreset::SoloMid,
    ] {
        let map = MapId(0);
        let world = watcher_path_match(map, preset);
        for unit in world.entities.iter() {
            let kind = *world.kind.get(unit).expect("a kind");
            if !matches!(
                kind,
                UnitKind::Watcher | UnitKind::Outpost | UnitKind::LotusPool
            ) {
                continue;
            }
            assert!(world.alive(unit));
            let pos = world.transform.get(unit).expect("standing").pos;
            assert!(
                !world.clearance.point_clear(pos, bota_proto::Fixed::ZERO),
                "map {map:?}: a live {kind:?} at {pos:?} must block planning"
            );
        }
    }
}

#[test]
fn a_watcher_by_a_lane_creep_opens_no_early_aggro_as_a_neutral_creep_does() {
    // Before the free-aggro mark a lane creep is called on only when it is
    // already busy: an enemy lane creep or a neutral creep within reach.
    let aggroable = |beside: fn(&mut World, Vec2)| {
        let mut world = World::new();
        let at = an_empty_spot(&world);
        let creep = thinking_creep_of(&mut world, Team::Radiant, at);
        beside(&mut world, at + Vec2::from_ints(0, 150));
        world.settle();
        assert!(world.clock() < world.schedule().free_aggro());
        world.aggroable_yet(creep)
    };
    assert!(!aggroable(|_, _| {}), "alone");
    assert!(aggroable(|world, at| {
        world.spawn_neutral(NeutralKind::Kobold, at, 0, 0);
    }));
    assert!(!aggroable(|world, at| {
        world.spawn_objective(&WATCHER, Team::Neutral, at);
    }));
}
