//! Lane waves, their routes, and the structures that open lanes.

use bota_core::{creep_spawn_pos, isqrt64, lane_polyline, map_of, rules};

use crate::game::{Lane, World, lane_routes, plan_radius};
use bota_proto::{CreepTier, Fixed, MapId, Team, UnitKind, Vec2};

use super::support::*;

/// Giving back up to a tower's footprint plus the widest marcher counts as
/// going round a tower, not walking back.
#[test]
fn no_route_on_any_map_walks_a_wave_backwards() {
    let slack = i64::from(
        plan_radius(rules::units(rules::TOWER_COLLISION)).to_int() + rules::WIDEST_MARCHER,
    );
    for map_id in [MapId(0), MapId(1)] {
        let map = map_of(map_id);
        let routes = lane_routes(map, &bota_core::default_rules(map));
        for (ti, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            for lane in map.lanes() {
                let route = &routes[ti][usize::from(lane)];
                assert!(!route.is_empty(), "the lane is walked");
                let mut line = lane_polyline(map, lane);
                if team == Team::Dire {
                    line.reverse();
                }
                let mut furthest = lane_progress(&line, creep_spawn_pos(map, team, lane));
                for (i, w) in route.iter().enumerate() {
                    let here = lane_progress(&line, *w);
                    assert!(
                        here + slack >= furthest,
                        "{team:?} lane {lane} on map {map_id:?} walks back along the lane at waypoint {i} ({},{}): {here} after {furthest}",
                        w.x.to_int(),
                        w.y.to_int()
                    );
                    furthest = furthest.max(here);
                }
            }
        }
    }
}

#[test]
fn mega_creep_bounties_keep_growing_past_the_combat_upgrade_cap() {
    let mut world = a_match_with_nobody_in_it(322, MapId(0));
    assert!(!next_mid_wave(&mut world, Team::Radiant).is_empty());
    let mut world = a_match_with_nobody_in_it(322, MapId(0));
    for &(_, _, at) in &rules::RADIANT_BARRACKS {
        fell_at(&mut world, at);
    }
    world.spawn_wave(1 + rules::WAVE_UPGRADE_PERIOD * (rules::WAVE_UPGRADE_CAP + 1));
    let ranged = world
        .entities
        .iter()
        .find(|e| {
            world.team.get(*e) == Some(&Team::Dire)
                && world.kind.get(*e) == Some(&UnitKind::CreepRanged)
        })
        .expect("mega ranged");
    assert_eq!(
        world.stats.get(ranged).expect("stats").max_hp,
        Fixed::from_int(1015)
    );
    let bounty = world.bounty.get(ranged).expect("bounty");
    assert_eq!(
        (bounty.gold.min, bounty.gold.max, bounty.xp),
        (112, 118, 22),
        "31 upgrades affect gold; mega combat stats and experience stay fixed"
    );
}

#[test]
fn a_creeps_spawn_tier_changes_its_world_fingerprint() {
    for (super_def, mega_def) in [
        (&bota_core::SUPER_MELEE_CREEP, &bota_core::MEGA_MELEE_CREEP),
        (&bota_core::SUPER_SIEGE_CREEP, &bota_core::MEGA_SIEGE_CREEP),
    ] {
        let spawn = |def| {
            let mut world = World::new();
            let creep = world.spawn_creep(def, Team::Radiant, Vec2::from_ints(5000, 5000), 0, 0);
            world.settle();
            world.health.get_mut(creep).expect("creep health").hp = Fixed::from_int(200);
            (world, creep)
        };
        let (super_world, super_creep) = spawn(super_def);
        let (mega_world, mega_creep) = spawn(mega_def);
        assert_eq!(
            shown(&super_world, None, super_creep).creep_tier,
            Some(CreepTier::Super)
        );
        assert_eq!(
            shown(&mega_world, None, mega_creep).creep_tier,
            Some(CreepTier::Mega)
        );
        assert_ne!(
            super_world.hash(),
            mega_world.hash(),
            "{:?} retains its historical spawn tier",
            super_def.kind
        );
    }
}

#[test]
fn normal_creeps_use_no_tier_hash_row_even_after_an_upgraded_slot_is_reused() {
    let mut world = World::new();
    let upgraded = world.spawn_creep(
        &bota_core::MEGA_MELEE_CREEP,
        Team::Radiant,
        Vec2::from_ints(5000, 5000),
        0,
        0,
    );
    assert_eq!(world.creep_tier.get(upgraded), Some(&CreepTier::Mega));
    assert!(world.despawn(upgraded));
    let normal = world.spawn_creep(
        &bota_core::MELEE_CREEP,
        Team::Radiant,
        Vec2::from_ints(5000, 5000),
        0,
        0,
    );
    world.settle();
    assert_eq!(
        normal.index(),
        upgraded.index(),
        "the retired slot is reused with a fresh generation"
    );
    assert_eq!(world.creep_tier.get(normal), None);
    assert_eq!(
        shown(&world, None, normal).creep_tier,
        Some(CreepTier::Normal)
    );
}

#[test]
fn side_lane_corners_and_ranged_spawn_rank_stay_walkable_and_match_742_geometry() {
    let mut world = a_match_with_nobody_in_it(744, MapId(0));
    for corner in rules::DOTA_TOP_CORNERS {
        assert!(
            world.clearance.walkable(corner),
            "TOP path_corner {corner:?} is walkable"
        );
    }
    for corner in rules::DOTA_BOT_CORNERS {
        assert!(
            world.clearance.walkable(corner),
            "BOT path_corner {corner:?} is walkable"
        );
    }
    assert!(rules::DOTA_TOP_CORNERS.len() >= 8);
    assert!(rules::DOTA_BOT_CORNERS.len() >= 8);
    assert_eq!(rules::WAVE_SPAWN_RANK, 310);

    // Spawn a late-game wave (wave 71: 4 melee + 2 ranged) so both ranged slots are checked.
    world.spawn_wave(71);
    for team in [Team::Radiant, Team::Dire] {
        for lane in [rules::LANE_MID, rules::LANE_TOP, rules::LANE_BOT] {
            let melee: Vec<Vec2> = world
                .entities
                .iter()
                .filter(|e| {
                    world.team.get(*e) == Some(&team)
                        && world.lane.get(*e) == Some(&Lane(lane))
                        && matches!(
                            world.kind.get(*e),
                            Some(UnitKind::CreepMelee | UnitKind::CreepFlagbearer)
                        )
                })
                .map(|e| world.pos(e).expect("melee pos"))
                .collect();
            let ranged: Vec<Vec2> = world
                .entities
                .iter()
                .filter(|e| {
                    world.team.get(*e) == Some(&team)
                        && world.lane.get(*e) == Some(&Lane(lane))
                        && world.kind.get(*e) == Some(&UnitKind::CreepRanged)
                })
                .map(|e| world.pos(e).expect("ranged pos"))
                .collect();
            assert_eq!(melee.len(), 4, "{team:?} lane {lane} spawned all 4 melee");
            assert_eq!(ranged.len(), 2, "{team:?} lane {lane} spawned all 2 ranged");
            for &pos in melee.iter().chain(&ranged) {
                assert!(
                    world.clearance.walkable(pos),
                    "{team:?} lane {lane} creep at {pos:?} is on walkable ground"
                );
            }
            let melee_cx = melee.iter().map(|p| p.x.to_int()).sum::<i32>() / melee.len() as i32;
            let melee_cy = melee.iter().map(|p| p.y.to_int()).sum::<i32>() / melee.len() as i32;
            let melee_center = Vec2::from_ints(melee_cx, melee_cy);
            for &rpos in &ranged {
                let dist = isqrt64(rpos.distance_squared(melee_center)) >> 16;
                assert!(
                    (250..=400).contains(&dist),
                    "{team:?} lane {lane} ranged creep distance {dist}u behind melee"
                );
            }
        }
    }
}
