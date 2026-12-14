//! Terrain, landmark and connectivity contracts for the simulation maps.

use std::collections::VecDeque;

use dotaoss_core::{DOTA_ID, MapDef, RuneSpotKind, hero_start_pos, map_of, rules};
use dotaoss_proto::{MapId, Team, Vec2};

use crate::game::{Clearance, terrain_of, tree_positions};

const CELLS: usize = rules::GRID_CELLS;

/// The full map (solo-mid plays on its ground via `RulePreset::SoloMid`).
fn dota_maps() -> [&'static MapDef; 1] {
    [map_of(DOTA_ID)]
}

fn cell(at: Vec2) -> (usize, usize) {
    let index = |v: i32| (v / rules::GRID_CELL_SIZE) as usize;
    (index(at.x.to_int()), index(at.y.to_int()))
}

fn distance_squared(a: Vec2, b: Vec2) -> i64 {
    let (dx, dy) = (
        i64::from(a.x.to_int() - b.x.to_int()),
        i64::from(a.y.to_int() - b.y.to_int()),
    );
    dx * dx + dy * dy
}

/// The cells a walker may cross: open ground the trees left open, each tree closing the four
/// cells about the corner it stands on.
fn open_cells(map: &'static MapDef) -> Vec<bool> {
    let field = Clearance::of_map(map);
    let mut open: Vec<bool> = (0..CELLS * CELLS)
        .map(|i| field.terrain().cell_open(i % CELLS, i / CELLS))
        .collect();
    for tree in tree_positions(map, terrain_of(map)) {
        let (tx, ty) = (tree.x.to_int() / 64, tree.y.to_int() / 64);
        for (cx, cy) in [(tx - 1, ty - 1), (tx, ty - 1), (tx - 1, ty), (tx, ty)] {
            if (0..CELLS as i32).contains(&cx) && (0..CELLS as i32).contains(&cy) {
                open[cy as usize * CELLS + cx as usize] = false;
            }
        }
    }
    open
}

/// The cells reachable from `from` through open cells, side by side.
fn reachable(open: &[bool], from: (usize, usize)) -> Vec<bool> {
    let mut seen = vec![false; CELLS * CELLS];
    let mut queue = VecDeque::from([from]);
    seen[from.1 * CELLS + from.0] = true;
    while let Some((x, y)) = queue.pop_front() {
        let neighbours = [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ];
        for (nx, ny) in neighbours {
            if nx < CELLS && ny < CELLS && open[ny * CELLS + nx] && !seen[ny * CELLS + nx] {
                seen[ny * CELLS + nx] = true;
                queue.push_back((nx, ny));
            }
        }
    }
    seen
}

#[test]
fn each_sides_lane_towers_stand_further_from_its_fountain_tier_by_tier() {
    for map in dota_maps() {
        for (team, towers) in [
            (Team::Radiant, map.radiant_towers),
            (Team::Dire, map.dire_towers),
        ] {
            let fountain = dotaoss_core::fountain_pos(map, team);
            for lane in [rules::LANE_MID, rules::LANE_TOP, rules::LANE_BOT] {
                let reach = |tier: u8| {
                    let found: Vec<Vec2> = towers
                        .iter()
                        .filter(|(l, t, _)| *l == lane && *t == tier)
                        .map(|(_, _, at)| *at)
                        .collect();
                    assert_eq!(found.len(), 1, "{team:?} lane {lane} tier {tier}");
                    distance_squared(found[0], fountain)
                };
                assert!(
                    reach(3) < reach(2) && reach(2) < reach(1),
                    "{team:?} lane {lane}: tiers out of order"
                );
            }
        }
    }
}

#[test]
fn authored_camp_blocking_volumes_extend_past_walkable_ground() {
    for map in dota_maps() {
        let terrain = Clearance::of_map(map);
        let closed = map
            .camps
            .iter()
            .filter(|camp| {
                let (x_min, y_min) = cell(camp.spawn_box.min);
                let (x_max, y_max) = cell(camp.spawn_box.max);
                (y_min..=y_max).any(|y| {
                    (x_min..=x_max).any(|x| {
                        let centre = dotaoss_core::CellGrid::cell_center((x, y));
                        camp.spawn_box.contains(centre) && !terrain.terrain().cell_open(x, y)
                    })
                })
            })
            .count();
        assert_eq!(closed, 16, "map {:?}", map.id);
    }
}

#[test]
fn every_camp_spawns_inside_its_box_on_walkable_ground() {
    for map in dota_maps() {
        let field = Clearance::of_map(map);
        for camp in map.camps {
            assert!(camp.spawn_box.contains(camp.pos), "{camp:?}");
            let (x, y) = cell(camp.pos);
            assert!(
                field.terrain().cell_open(x, y),
                "camp at {:?} on closed ground",
                camp.pos
            );
        }
    }
}

#[test]
fn no_tree_stands_on_a_landmark() {
    for map in dota_maps() {
        let mut landmarks: Vec<Vec2> = map.fountains.to_vec();
        landmarks.extend(map.ancients.iter().flatten());
        landmarks.extend(map.radiant_towers.iter().map(|(_, _, at)| *at));
        landmarks.extend(map.dire_towers.iter().map(|(_, _, at)| *at));
        landmarks.extend(
            map.barracks
                .iter()
                .flat_map(|side| side.iter().map(|(_, _, at)| *at)),
        );
        landmarks.extend(map.fillers.iter().flat_map(|side| side.iter().copied()));
        landmarks.extend(map.creep_spawns.iter().flatten());
        landmarks.extend(map.camps.iter().map(|camp| camp.pos));
        landmarks.extend(map.outposts.iter().map(|outpost| outpost.at));
        landmarks.extend(
            map.watchers
                .iter()
                .chain(map.shrines)
                .chain(map.lotus_pools),
        );
        landmarks.extend(map.twin_gates.iter().map(|gate| gate.at));
        landmarks.extend(map.rune_spots.iter().map(|spot| spot.at));
        // A landmark can stand near a tree, so only the trunk must be clear.
        let clear = i64::from(rules::TREE_RADIUS);
        for tree in tree_positions(map, terrain_of(map)) {
            for &landmark in &landmarks {
                assert!(
                    distance_squared(tree, landmark) >= clear * clear,
                    "a tree at {tree:?} stands on the landmark at {landmark:?}"
                );
            }
        }
    }
}

#[test]
fn each_sides_base_reaches_the_other_and_every_camp_and_rune_over_open_ground() {
    for map in dota_maps() {
        let open = open_cells(map);
        for (from, to) in [(Team::Radiant, Team::Dire), (Team::Dire, Team::Radiant)] {
            let reached = reachable(&open, cell(hero_start_pos(map, from)));
            let mut goals = vec![hero_start_pos(map, to)];
            goals.extend(map.camps.iter().map(|camp| camp.pos));
            goals.extend(map.rune_spots.iter().map(|spot| spot.at));
            for goal in goals {
                let (x, y) = cell(goal);
                assert!(
                    reached[y * CELLS + x],
                    "{goal:?} cannot be walked to from {from:?}"
                );
            }
        }
    }
}

#[test]
fn both_sides_hold_as_many_of_each_landmark() {
    for map in dota_maps() {
        for lane in [rules::LANE_MID, rules::LANE_TOP, rules::LANE_BOT] {
            for tier in 1..=4 {
                let count = |towers: &[(u8, u8, Vec2)]| {
                    towers
                        .iter()
                        .filter(|(l, t, _)| *l == lane && *t == tier)
                        .count()
                };
                assert_eq!(count(map.radiant_towers), count(map.dire_towers));
            }
        }
        assert_eq!(map.barracks[0].len(), map.barracks[1].len());
        assert_eq!(map.fillers[0].len(), map.fillers[1].len());
        let half = |at: Vec2| match at.x.to_int() + at.y.to_int() < rules::MAP_SIZE {
            true => Team::Radiant,
            false => Team::Dire,
        };
        let per_side = |spots: &mut dyn Iterator<Item = Vec2>| {
            let teams: Vec<Team> = spots.map(half).collect();
            (
                teams.iter().filter(|t| **t == Team::Radiant).count(),
                teams.iter().filter(|t| **t == Team::Dire).count(),
            )
        };
        for (what, (radiant, dire)) in [
            ("outposts", per_side(&mut map.outposts.iter().map(|o| o.at))),
            ("shrines", per_side(&mut map.shrines.iter().copied())),
            (
                "lotus pools",
                per_side(&mut map.lotus_pools.iter().copied()),
            ),
            (
                "twin gates",
                per_side(&mut map.twin_gates.iter().map(|g| g.at)),
            ),
        ] {
            assert_eq!(radiant, dire, "{what}");
        }
        for outpost in map.outposts {
            assert_eq!(outpost.home, half(outpost.at));
        }
        let jungle = |team: Team| {
            map.rune_spots
                .iter()
                .filter(|spot| spot.kind == RuneSpotKind::Jungle(team))
                .count()
        };
        assert_eq!(jungle(Team::Radiant), jungle(Team::Dire));
    }
}

#[test]
fn every_active_lane_segment_fits_its_widest_creep_in_both_directions() {
    for map in dotaoss_core::MAPS.iter() {
        let field = Clearance::of_map(map);
        let rules = dotaoss_core::default_rules(map);
        let routes = crate::game::lane_routes(map, &rules);
        let room = rules::units(rules::WIDEST_MARCHER);
        for (side, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            let obstacles = crate::game::Obstacles {
                field: &field,
                extra: &[],
                base_blockers: dotaoss_core::active_base_blockers(map, &rules),
                team,
                fissures: &[],
                skip_fissure_of: None,
            };
            for lane in map.lanes() {
                let route = &routes[side][usize::from(lane)];
                assert!(route.len() > 1, "map {:?} {team:?} lane {lane}", map.id);
                for leg in route.windows(2) {
                    assert!(
                        obstacles.map_clear(leg[0], leg[1], room),
                        "map {:?} {team:?} lane {lane}: blocked leg {:?} -> {:?}",
                        map.id,
                        leg[0],
                        leg[1]
                    );
                }
            }
        }
    }
}

#[test]
fn a_closed_lane_returns_an_error_instead_of_joining_its_stops() {
    let map = map_of(MapId(0));
    let mut cells = dotaoss_core::CellGrid::open();
    for row in 0..CELLS {
        for column in CELLS / 2 - 1..=CELLS / 2 + 1 {
            cells.close_cell(column, row);
        }
    }
    let field = Clearance::from_cells(cells);
    let routes = crate::game::lane_routes_on(
        map,
        &dotaoss_core::default_rules(map),
        &field,
        &mut crate::game::Planner::new(),
    );
    for side in routes {
        assert!(side[usize::from(rules::LANE_MID)].is_err());
    }
}

#[test]
fn every_numbered_start_is_on_open_ground_in_its_own_base() {
    for map in dotaoss_core::MAPS.iter() {
        let field = Clearance::of_map(map);
        for team in [Team::Radiant, Team::Dire] {
            let home = dotaoss_core::fountain_pos(map, team);
            let away = dotaoss_core::fountain_pos(map, team.enemy());
            let starts = dotaoss_core::hero_starts(map, team);
            for start in starts.iter().filter(|start| start.team_slot.is_some()) {
                assert!(
                    field.fits_at(start.at, rules::units(24)),
                    "map {:?} {team:?} start {:?}",
                    map.id,
                    start
                );
                assert!(
                    start.at.distance_squared(home) < start.at.distance_squared(away),
                    "map {:?} {team:?} start {:?}",
                    map.id,
                    start
                );
            }
        }
    }
}

#[test]
fn a_ward_on_blocked_ground_inside_the_authored_box_prevents_the_camp_from_filling() {
    let map = map_of(MapId(0));
    let mut world = crate::game::World::on_map(map);
    let field = Clearance::of_map(map);
    let location = map
        .camps
        .iter()
        .enumerate()
        .find_map(|(index, camp)| {
            let (min_x, min_y) = cell(camp.spawn_box.min);
            let (max_x, max_y) = cell(camp.spawn_box.max);
            let point = (min_y..=max_y)
                .flat_map(|y| (min_x..=max_x).map(move |x| (x, y)))
                .filter(|&(x, y)| !field.terrain().cell_open(x, y))
                .map(dotaoss_core::CellGrid::cell_center)
                .find(|&at| camp.spawn_box.contains(at))?;
            Some((index, point))
        })
        .expect("a camp box covering blocked ground");
    let (index, at) = location;
    let camp = index as u8;
    let spawned = |world: &crate::game::World| {
        world.entities.iter().any(|unit| {
            world
                .camp_home
                .get(unit)
                .is_some_and(|home| home.camp == Some(camp))
        })
    };
    let mut clear = crate::game::World::on_map(map);
    clear.fill_camps_now();
    assert!(spawned(&clear));
    world.spawn_unit(&dotaoss_core::OBSERVER_WARD, Team::Radiant, at);
    world.settle();
    world.fill_camps_now();
    assert!(
        !spawned(&world),
        "ward at {at:?} is inside the authored occupancy volume"
    );
}

#[test]
fn every_camp_has_a_walkable_spawn_area_inside_its_blocking_box() {
    for map in dota_maps() {
        let mut world = crate::game::World::on_map(map);
        world.fill_camps_now();
        let mut count = vec![0usize; map.camps.len()];
        for entity in world.entities.iter() {
            let Some(camp) = world.camp_home.get(entity).and_then(|home| home.camp) else {
                continue;
            };
            let at = world.pos(entity).expect("standing neutral");
            let index = usize::from(camp);
            let box_ = map.camps[index].spawn_box;
            assert!(
                box_.contains(at),
                "camp {index}: spawn {at:?} outside {box_:?}"
            );
            assert!(
                world.clearance.walkable(at),
                "camp {index}: spawn {at:?} is on blocked ground"
            );
            count[index] += 1;
        }
        for (index, camp) in map.camps.iter().enumerate() {
            assert!(dotaoss_core::CellGrid::cell_of(camp.spawn_box.min).is_some());
            assert!(dotaoss_core::CellGrid::cell_of(camp.spawn_box.max).is_some());
            assert!(count[index] != 0, "camp {index} never spawned");
        }
    }
}

#[test]
fn every_building_has_adjacent_walkable_ground_and_a_unique_origin() {
    for map in dotaoss_core::MAPS.iter() {
        let field = Clearance::of_map(map);
        let mut origins = std::collections::BTreeSet::new();
        let buildings = map
            .radiant_towers
            .iter()
            .chain(map.dire_towers)
            .map(|building| building.2)
            .chain(
                map.barracks
                    .into_iter()
                    .flatten()
                    .map(|building| building.2),
            )
            .chain(map.fillers.into_iter().flatten().copied())
            .chain(map.fountains)
            .chain(map.ancients.into_iter().flatten());
        for at in buildings {
            assert!(
                dotaoss_core::CellGrid::cell_of(at).is_some(),
                "building lies outside map {:?}: {at:?}",
                map.id
            );
            assert!(
                origins.insert((at.x.raw, at.y.raw)),
                "two buildings at {at:?}"
            );
            let adjacent = (1..=8).any(|ring| {
                let distance = ring * rules::GRID_CELL_SIZE;
                [
                    (-1, -1),
                    (-1, 0),
                    (-1, 1),
                    (0, -1),
                    (0, 1),
                    (1, -1),
                    (1, 0),
                    (1, 1),
                ]
                .into_iter()
                .any(|(x, y)| {
                    field.fits_at(
                        at + Vec2::from_ints(x * distance, y * distance),
                        rules::units(24),
                    )
                })
            });
            assert!(
                adjacent,
                "map {:?} has no approach to the building at {at:?}",
                map.id
            );
        }
    }
}

#[test]
fn fog_walls_leave_player_starts_and_wave_spawners_visible() {
    for map in dotaoss_core::MAPS.iter() {
        let walls = crate::game::build_fow_walls(terrain_of(map));
        let ground = crate::game::Ground::of(terrain_of(map));
        let tier = |at| ground.tier(at);
        let sight = dotaoss_core::SightBlock::lay(&tier, &walls, [], []);
        for (index, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            let points = dotaoss_core::hero_starts(map, team)
                .iter()
                .map(|start| start.at)
                .chain(
                    map.lanes()
                        .map(|lane| map.creep_spawns[index][usize::from(lane)]),
                );
            for at in points {
                let cell = dotaoss_core::CellGrid::cell_of(at).expect("inside the fog field");
                assert!(
                    !sight.stops(cell, tier(at)),
                    "map {:?} {team:?} closed spawn {at:?}",
                    map.id
                );
            }
        }
    }
}

#[test]
fn lower_ground_loses_sight_across_real_rises_in_both_layouts() {
    for map in [map_of(MapId(0)), map_of(dotaoss_core::DEMO_ID)] {
        let ground = crate::game::Ground::of(terrain_of(map));
        let tier = |point| ground.tier(point);
        let sight = dotaoss_core::SightBlock::of_ground(&tier);
        let center = dotaoss_core::CellGrid::cell_center;
        let mut rises = 0;
        for y in 0..CELLS {
            for x in 0..CELLS - 6 {
                let low = center((x, y));
                let high = center((x + 6, y));
                if !ground.cell_walkable(x, y)
                    || !ground.cell_walkable(x + 6, y)
                    || tier(low) >= tier(high)
                {
                    continue;
                }
                let through = (x + 1..x + 6).map(|x| tier(center((x, y))));
                if through.max() != Some(tier(high)) {
                    continue;
                }
                assert!(
                    !sight.clear(low, tier(low), high),
                    "low ground sees over the rise: {low:?} -> {high:?}"
                );
                assert!(
                    sight.clear(high, tier(high), low),
                    "high ground cannot see down: {high:?} -> {low:?}"
                );
                rises += 1;
            }
        }
        assert!(
            rises > 0,
            "map {:?} has no walkable low-to-high sight line",
            map.id
        );
    }
}

/// The Dire tier-one mid tower, as the map table places it.
fn dire_mid_tier_one() -> Vec2 {
    rules::DIRE_TOWERS
        .iter()
        .find(|&&(lane, tier, _)| lane == rules::LANE_MID && tier == 1)
        .map(|&(_, _, at)| at)
        .expect("the Dire mid tier-one tower")
}

/// The anchor of the landmark table: one position typed by hand, the Dire tier-one mid tower
/// where the 7.42 map package puts it, so an import of another map shows here as well as in the
/// importer's own check against the install. The 7.41f map had it 365 units nearer the river,
/// over the top of the ramp from the river onto the Dire mid lane of the 7.42 ground.
#[test]
fn the_dire_mid_tower_stands_where_the_742_map_places_it() {
    assert_eq!(dire_mid_tier_one(), Vec2::from_ints(10048, 10064));
}

/// The centres of the walkable dry cells beside walkable river water within `radius` of `at`:
/// the tops of the ramps the river's banks rise by there.
fn bank_tops(map: &'static MapDef, at: Vec2, radius: i32) -> Vec<Vec2> {
    let ground = crate::game::Ground::of(terrain_of(map));
    let half = rules::GRID_CELL_SIZE / 2;
    let centre = |x: usize, y: usize| {
        Vec2::from_ints(
            x as i32 * rules::GRID_CELL_SIZE + half,
            y as i32 * rules::GRID_CELL_SIZE + half,
        )
    };
    let wet = |x: usize, y: usize| ground.cell_walkable(x, y) && ground.water(centre(x, y));
    let mut tops = Vec::new();
    for y in 1..CELLS - 1 {
        for x in 1..CELLS - 1 {
            let here = centre(x, y);
            if !here.within(at, rules::units(radius)) || !ground.cell_walkable(x, y) || wet(x, y) {
                continue;
            }
            if wet(x - 1, y) || wet(x + 1, y) || wet(x, y - 1) || wet(x, y + 1) {
                tops.push(here);
            }
        }
    }
    tops
}

/// The Dire tier-one mid tower does not reach the ramp from the river onto its lane: a hero
/// standing on the ramp's top is no target of it, and the same hero a step inside the tower's
/// reach on the way to it is. On the 7.41f tower spot over the 7.42 ground, which is what the
/// client drew while the server kept the old map, the ramp's top lay 216 units inside the reach.
#[test]
fn a_hero_on_the_dire_mid_ramp_is_out_of_the_tier_one_towers_reach_and_in_it_a_step_closer() {
    let map = map_of(MapId(0));
    let at = dire_mid_tier_one();
    let tops = bank_tops(map, at, 1500);
    let top = *tops
        .iter()
        .min_by_key(|top| distance_squared(**top, at))
        .expect("a river bank near the Dire mid tower");
    let scene = |stand: Vec2| {
        let mut world = crate::game::World::on_map(map);
        let tower = world
            .entities
            .iter()
            .find(|&unit| world.pos(unit) == Some(at))
            .expect("the tower standing");
        let hero = super::support::seat_hero(&mut world, 0, Team::Radiant, stand);
        // A Dire ward beside the hero: the tower's side sees it by night too (a tier one sees 800
        // by night), so what is tested is the reach, not the sight.
        world.spawn_unit(&dotaoss_core::OBSERVER_WARD, Team::Dire, stand);
        world.settle();
        super::support::run(&mut world, 2);
        let reach = world.stats.get(tower).expect("settled").attack_range;
        assert!(
            world.can_see_of(tower, hero),
            "the tower's side sees the hero"
        );
        (
            world.within_reach(tower, hero, reach),
            world.target_of(tower) == Some(hero),
        )
    };
    assert_eq!(
        scene(top),
        (false, false),
        "a hero on the ramp's top at {top:?} is out of the tower's reach"
    );
    // A step of 32 units inside the reach, centre to centre, on the line from the tower to the top.
    let inside_reach =
        f64::from(rules::TOWER_ATTACK_RANGE + rules::TOWER_BOUND + rules::HERO_BOUND - 32);
    let (dx, dy) = (
        f64::from((top.x - at.x).to_int()),
        f64::from((top.y - at.y).to_int()),
    );
    let scale = inside_reach / dx.hypot(dy);
    let inside = at + Vec2::from_ints((dx * scale).round() as i32, (dy * scale).round() as i32);
    assert_eq!(
        scene(inside),
        (true, true),
        "a hero a step inside the reach at {inside:?}, on the way from the ramp, is its target"
    );
}

#[test]
fn embedded_binary_maps_decode_completely_and_cover_every_cell() {
    let dota = crate::game::decode_map_blob(crate::game::DOTA_MAP_BYTES, rules::TREE_LANE_CLEAR)
        .expect("dota_map.bin decodes");
    assert_eq!(dota.terrain_rle.len(), 8063);
    assert_eq!(dota.trees.len(), 2405);
    assert_eq!(dota.fow_blockers.len(), 11);
    assert_eq!(
        dota.fow_blockers.iter().map(|w| w.len()).sum::<usize>(),
        393
    );
    assert_eq!(
        dota.terrain_rle
            .iter()
            .map(|&(run, _)| usize::from(run))
            .sum::<usize>(),
        CELLS * CELLS
    );

    let demo =
        crate::game::decode_map_blob(crate::game::DEMO_MAP_BYTES, 0).expect("demo_map.bin decodes");
    assert_eq!(demo.terrain_rle.len(), 1516);
    assert_eq!(demo.trees.len(), 187);
    assert_eq!(demo.fow_blockers.len(), 1);
    assert_eq!(demo.fow_blockers[0].len(), 77);
    assert_eq!(
        demo.terrain_rle
            .iter()
            .map(|&(run, _)| usize::from(run))
            .sum::<usize>(),
        CELLS * CELLS
    );
}

#[test]
fn malformed_map_blobs_are_rejected_without_panicking() {
    use crate::game::{MapBlobError, decode_map_blob};

    assert_eq!(decode_map_blob(&[], 0), Err(MapBlobError::UnexpectedEof));
    assert_eq!(
        decode_map_blob(b"NOPE\x01\x00", 0),
        Err(MapBlobError::BadMagic)
    );
    assert_eq!(
        decode_map_blob(b"BMAP\x02\x00", 0),
        Err(MapBlobError::UnsupportedVersion(2))
    );

    // Oversized count is rejected before any allocation.
    let mut huge_count = Vec::from(&b"BMAP\x01\x00"[..]);
    huge_count.extend_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        decode_map_blob(&huge_count, 0),
        Err(MapBlobError::CountTooLarge)
    );

    // Truncated valid blob at every byte boundary is rejected cleanly.
    let mut valid = Vec::from(&b"BMAP\x01\x00"[..]);
    valid.extend_from_slice(&2u32.to_le_bytes()); // 2 RLE runs covering 288 * 288 = 82,944 cells
    valid.extend_from_slice(&65_535u16.to_le_bytes());
    valid.push(0x81);
    valid.extend_from_slice(&17_409u16.to_le_bytes());
    valid.push(0x04);
    valid.extend_from_slice(&1u32.to_le_bytes()); // 1 tree
    valid.extend_from_slice(&10i16.to_le_bytes());
    valid.extend_from_slice(&(-20i16).to_le_bytes());
    valid.extend_from_slice(&1u32.to_le_bytes()); // 1 wall
    valid.extend_from_slice(&1u32.to_le_bytes()); // 1 point
    valid.extend_from_slice(&30i16.to_le_bytes());
    valid.extend_from_slice(&40i16.to_le_bytes());
    assert!(decode_map_blob(&valid, 0).is_ok());

    for cut in 0..valid.len() {
        assert_eq!(
            decode_map_blob(&valid[..cut], 0),
            Err(MapBlobError::UnexpectedEof),
            "truncated at byte {cut}"
        );
    }

    // Zero-length RLE run is rejected.
    let mut zero_run = Vec::from(&b"BMAP\x01\x00"[..]);
    zero_run.extend_from_slice(&1u32.to_le_bytes());
    zero_run.extend_from_slice(&0u16.to_le_bytes());
    zero_run.push(0x81);
    assert_eq!(
        decode_map_blob(&zero_run, 0),
        Err(MapBlobError::ZeroTerrainRun)
    );

    // Under-coverage and over-coverage of the 288 * 288 grid are rejected.
    let mut under = Vec::from(&b"BMAP\x01\x00"[..]);
    under.extend_from_slice(&1u32.to_le_bytes());
    under.extend_from_slice(&4u16.to_le_bytes());
    under.push(0x81);
    assert_eq!(
        decode_map_blob(&under, 0),
        Err(MapBlobError::InvalidTerrainCoverage)
    );

    let mut over = Vec::from(&b"BMAP\x01\x00"[..]);
    over.extend_from_slice(&2u32.to_le_bytes());
    over.extend_from_slice(&65_535u16.to_le_bytes());
    over.push(0x81);
    over.extend_from_slice(&17_410u16.to_le_bytes());
    over.push(0x04);
    assert_eq!(
        decode_map_blob(&over, 0),
        Err(MapBlobError::InvalidTerrainCoverage)
    );

    // Cumulative wall-point budget across multiple walls is enforced.
    let mut many_wall_pts = Vec::from(&b"BMAP\x01\x00"[..]);
    many_wall_pts.extend_from_slice(&2u32.to_le_bytes());
    many_wall_pts.extend_from_slice(&65_535u16.to_le_bytes());
    many_wall_pts.push(0x81);
    many_wall_pts.extend_from_slice(&17_409u16.to_le_bytes());
    many_wall_pts.push(0x04);
    many_wall_pts.extend_from_slice(&0u32.to_le_bytes()); // 0 trees
    many_wall_pts.extend_from_slice(&2u32.to_le_bytes()); // 2 walls
    many_wall_pts.extend_from_slice(&10_000u32.to_le_bytes());
    many_wall_pts.resize(many_wall_pts.len() + 10_000 * 4, 0);
    many_wall_pts.extend_from_slice(&6_385u32.to_le_bytes()); // 10,000 + 6,385 > 16,384
    many_wall_pts.resize(many_wall_pts.len() + 6_385 * 4, 0);
    assert_eq!(
        decode_map_blob(&many_wall_pts, 0),
        Err(MapBlobError::CountTooLarge)
    );

    // Trailing bytes are rejected.
    let mut trailing = valid;
    trailing.push(0);
    assert_eq!(
        decode_map_blob(&trailing, 0),
        Err(MapBlobError::TrailingBytes)
    );
}

#[test]
fn dota_tree_statics_preserve_every_imported_source_identity_without_lane_or_base_carving() {
    let map = map_of(DOTA_ID);
    let terrain = terrain_of(map);
    let expected: Vec<_> = terrain
        .trees
        .iter()
        .map(|&(x, y)| Vec2::from_ints(i32::from(x), i32::from(y)))
        .collect();
    assert_eq!(
        tree_positions(map, terrain),
        expected,
        "source tree identities retain importer order and complete membership"
    );
    assert!(
        expected.len() <= dotaoss_proto::limits::MAX_STATIC_TREES,
        "the complete sourced forest fits the protocol bound"
    );
    assert_eq!(
        expected.len(),
        2405,
        "build 7029 active ent_dota_tree entity count"
    );
}

#[test]
fn demo_map_preserves_authored_trees_within_500u_of_fountain() {
    let demo_map = map_of(dotaoss_core::DEMO_ID);
    let demo_terrain = crate::game::demo_terrain();
    let placed = tree_positions(demo_map, demo_terrain);
    assert_eq!(
        placed.len(),
        demo_terrain.trees.len(),
        "demo map must preserve all {} authored trees",
        demo_terrain.trees.len(),
    );
}
