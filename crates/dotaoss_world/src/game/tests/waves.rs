//! Lane waves, their routes, and the structures that open lanes.

use dotaoss_core::{creep_spawn_pos, isqrt64, lane_polyline, map_of, rules};

use crate::game::{Lane, World, lane_routes, plan_radius};
use dotaoss_proto::{CreepTier, Fixed, MapId, Team, UnitKind, Vec2};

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
        let routes = lane_routes(map, &dotaoss_core::default_rules(map));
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
        (
            &dotaoss_core::SUPER_MELEE_CREEP,
            &dotaoss_core::MEGA_MELEE_CREEP,
        ),
        (
            &dotaoss_core::SUPER_SIEGE_CREEP,
            &dotaoss_core::MEGA_SIEGE_CREEP,
        ),
    ] {
        let spawn = |def| {
            let mut world = World::new(&crate::KITS);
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
    let mut world = World::new(&crate::KITS);
    let upgraded = world.spawn_creep(
        &dotaoss_core::MEGA_MELEE_CREEP,
        Team::Radiant,
        Vec2::from_ints(5000, 5000),
        0,
        0,
    );
    assert_eq!(world.creep_tier.get(upgraded), Some(&CreepTier::Mega));
    assert!(world.despawn(upgraded));
    let normal = world.spawn_creep(
        &dotaoss_core::MELEE_CREEP,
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

/// Steps the world to the next wave spawn and hands back that wave's mid
/// creeps of one side.
fn next_mid_wave(
    world: &mut crate::game::World,
    team: dotaoss_proto::Team,
) -> Vec<crate::game::Entity> {
    let before: Vec<crate::game::Entity> = world.entities.iter().collect();
    loop {
        world.advance_trusted(&[]);
        let fresh: Vec<crate::game::Entity> = world
            .entities
            .iter()
            .filter(|e| {
                !before.contains(e)
                    && world.march.get(*e).is_some()
                    && world.lane.get(*e).copied() == Some(crate::game::Lane(rules::LANE_MID))
                    && world.team.get(*e).copied() == Some(team)
            })
            .collect();
        if !fresh.is_empty() {
            return fresh;
        }
    }
}

/// Creeps alone finish a match: with nobody seated and the Radiant's buildings gone but for its Ancient, the Dire's waves
/// walk up to it and bring it down, in the same tick of the same world every time.
#[test]
fn creeps_without_heroes_bring_down_a_bare_ancient_the_same_way_every_time() {
    let play = || {
        let mut world = a_match_with_nobody_in_it(7, MapId(0));
        let towers = world.map.radiant_towers.iter().map(|&(_, _, at)| at);
        let barracks = rules::RADIANT_BARRACKS.iter().map(|&(_, _, at)| at);
        for at in towers.chain(barracks).collect::<Vec<_>>() {
            fell_at(&mut world, at);
        }
        let longest = world.schedule().horn + 10 * 60 * rules::TICKS_PER_SECOND;
        while world.victor().is_none() && world.tick < longest {
            world.step();
        }
        (world.tick, world.victor(), world.hash())
    };
    let ended = play();
    assert_eq!(ended.1, Some(Team::Dire), "tick {}", ended.0);
    assert_eq!(play(), ended);
}

/// How far along a lane's centerline a point stands, in world units: the
/// length of the line up to the point's foot on its nearest segment.
fn lane_progress(line: &[dotaoss_proto::Vec2], pos: dotaoss_proto::Vec2) -> i64 {
    let at = |v: dotaoss_proto::Vec2| (i64::from(v.x.to_int()), i64::from(v.y.to_int()));
    let (px, py) = at(pos);
    let mut nearest: Option<(i64, i64)> = None;
    let mut walked = 0;
    for seg in line.windows(2) {
        let (ax, ay) = at(seg[0]);
        let (bx, by) = at(seg[1]);
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = (dx * dx + dy * dy).max(1);
        let len = len2.isqrt();
        let t = ((px - ax) * dx + (py - ay) * dy).clamp(0, len2);
        let (fx, fy) = (ax + dx * t / len2, ay + dy * t / len2);
        let off = (px - fx).pow(2) + (py - fy).pow(2);
        if nearest.is_none_or(|(had, _)| off < had) {
            nearest = Some((off, walked + t / len));
        }
        walked += len;
    }
    nearest.map_or(0, |(_, progress)| progress)
}

/// A realtime match on a map with nobody seated.
fn a_match_with_nobody_in_it(match_id: u64, map: dotaoss_proto::MapId) -> crate::game::World {
    let config = crate::game::MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        match_id,
        stream: match_id,
        master_key: [0; 32],
        picks: vec![],
        map,
        rules: dotaoss_core::default_rules(dotaoss_core::map_of(map)),
        mode: dotaoss_proto::TickMode::Realtime,
        ack_timeout_ticks: 0,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        catalogue: dotaoss_core::Catalogue::FULL,
    };
    World::for_match(&crate::KITS, &config, config.rng())
}
