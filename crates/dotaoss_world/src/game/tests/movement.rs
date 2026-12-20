//! Walking, routes round what stands, and bodies eased apart.

use dotaoss_core::{CellGrid, isqrt64, map_of, rules};

use crate::game::{Clearance, Ground, World, circle_stops, find_path, plan_radius};
use dotaoss_proto::{Fixed, MapId, Vec2};

/// A xorshift stream of draws from a seed.
fn xorshift(mut seed: u64) -> impl FnMut() -> u64 {
    move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    }
}

#[test]
fn the_integer_square_root_is_the_floor_of_the_real_one() {
    for n in 0..4096i64 {
        let root = isqrt64(n);
        assert!(root * root <= n, "root squared must not pass n: {n}");
        assert!((root + 1) * (root + 1) > n, "the root must be the floor");
    }
    let mut draw = xorshift(0x1234_5678_9abc_def0);
    for _ in 0..16_384 {
        let n = (draw() >> 1) as i64;
        let root = i128::from(isqrt64(n));
        assert!(root * root <= i128::from(n));
        assert!((root + 1) * (root + 1) > i128::from(n));
    }
    assert_eq!(isqrt64(i64::MAX), 3_037_000_499);
}

#[test]
fn a_walk_to_where_no_way_leads_ends_at_the_nearest_spot_got_to() {
    let mut cells = CellGrid::open();
    let wall = 100;
    for cy in 0..rules::GRID_CELLS {
        cells.close_cell(wall, cy);
    }
    let grid = Clearance::from_cells(cells);
    let from = Vec2::from_ints(1000, 1000);
    let beyond = Vec2::from_ints(10000, 1000);
    let body = rules::units(rules::HERO_COLLISION);
    let path = find_path(&grid, from, beyond, body);
    let end = *path.last().expect("it walks somewhere");
    assert!(
        end.x.to_int() < wall as i32 * rules::GRID_CELL_SIZE,
        "it stops this side of the wall: {end:?}"
    );
    assert!(
        end.x.to_int() >= (wall as i32 - 1) * rules::GRID_CELL_SIZE,
        "right up against it: {end:?}"
    );
    // A spot that can be stood on and reached is the walk's own end.
    let there = Vec2::from_ints(5000, 3000);
    assert_eq!(find_path(&grid, from, there, body).last(), Some(&there));
}

#[test]
fn a_capsule_is_stopped_by_a_circle_exactly_where_the_circle_stops_it() {
    let at = Vec2::from_ints(3000, 4000);
    let theirs = Fixed::from_int(48);
    let field = Clearance::build(CellGrid::open(), vec![(at, theirs)]);
    let radius = Fixed::from_int(8);
    let mut draw = xorshift(0x0dd0_5eed_1234_5678);
    let mut stopped = 0;
    let mut free = 0;
    for _ in 0..4096 {
        let from = Vec2::from_ints(
            (draw() % rules::MAP_SIZE as u64) as i32,
            (draw() % rules::MAP_SIZE as u64) as i32,
        );
        let to = Vec2::from_ints(
            (draw() % rules::MAP_SIZE as u64) as i32,
            (draw() % rules::MAP_SIZE as u64) as i32,
        );
        let reference = !field
            .circles()
            .iter()
            .any(|&(centre, their)| circle_stops(centre, their, from, to, radius, true));
        assert_eq!(
            field.capsule_clear(from, to, radius),
            reference,
            "from {from:?} to {to:?}"
        );
        if reference { free += 1 } else { stopped += 1 }
    }
    assert!(stopped > 0 && free > 0, "both answers have to be seen");
}

#[test]
fn the_demo_lake_is_walled_by_its_shore_and_crossed_at_its_ford() {
    let map = map_of(MapId(1));
    let ground = Ground::of(crate::game::terrain_of(map));
    let cell = |x: i32, y: i32| {
        (
            (x / rules::GRID_CELL_SIZE) as usize,
            (y / rules::GRID_CELL_SIZE) as usize,
        )
    };
    // The lane's ford: shallow water, walked through.
    let (fx, fy) = cell(8768, 9024);
    assert!(ground.cell_walkable(fx, fy), "the ford is walked");
    assert!(
        ground.water(Vec2::from_ints(8768, 9024)),
        "and it is water underfoot"
    );
    // The rocks ringing the lake bar the way outside the openings.
    for (x, y) in [(7968, 8864), (8032, 8928)] {
        let (cx, cy) = cell(x, y);
        assert!(
            !ground.cell_walkable(cx, cy),
            "the shore at ({x},{y}) is not walked over"
        );
    }
    // The fountain structures close their own ground too.
    for at in map.fountains {
        let (cx, cy) = cell(at.x.to_int(), at.y.to_int());
        assert!(
            !ground.cell_walkable(cx, cy),
            "a fountain is stood beside, not inside"
        );
    }
}

#[test]
fn move_deep_inside_wide_unwalkable_block_approaches_edge_instead_of_freezing() {
    let mut cells = CellGrid::open();
    // 20x20 GridNav cells = 1280x1280 blocked slab (wider than OPEN_SEARCH_NODES).
    for cy in 80..100 {
        for cx in 80..100 {
            cells.close_cell(cx, cy);
        }
    }
    let grid = Clearance::from_cells(cells);
    let from = Vec2::from_ints(70 * rules::GRID_CELL_SIZE, 90 * rules::GRID_CELL_SIZE);
    let deep = Vec2::from_ints(90 * rules::GRID_CELL_SIZE, 90 * rules::GRID_CELL_SIZE);
    let body = rules::units(rules::HERO_COLLISION);
    let path = find_path(&grid, from, deep, body);
    for (start, end) in std::iter::once(from)
        .chain(path.iter().copied())
        .zip(path.iter().copied())
    {
        assert!(
            grid.capsule_clear(start, end, body),
            "route must clear the slab: {start:?} to {end:?}"
        );
    }
    let end = *path
        .last()
        .expect("planner must approach edge of a wide blocked slab instead of returning 0 nodes");
    let slab_west = 80 * rules::GRID_CELL_SIZE;
    assert!(
        end.x.to_int() < slab_west && end.x.to_int() >= slab_west - rules::GRID_CELL_SIZE,
        "walker must stop right outside the slab's western edge ({slab_west}): end={end:?}"
    );
}

#[test]
fn move_to_tight_body_clearance_spot_retries_at_collision_radius() {
    let mut world = World::new();
    let body = rules::units(rules::HERO_COLLISION);
    let start = Vec2::from_ints(3200, 3200);
    // Target node sits 29u from a circle's edge: fits collision (27u) but not plan_radius (32u).
    let target = Vec2::from_ints(3232, 3200);
    let obstacle = target + Vec2::from_ints(29 + 32, 0);
    world.clearance = Box::new(Clearance::build(
        CellGrid::open(),
        vec![(obstacle, Fixed::from_int(32))],
    ));
    assert!(world.clearance.fits_at(target, body));
    assert!(!world.clearance.fits_at(target, plan_radius(body)));
    let path = find_path(&world.clearance, start, target, body);
    assert_eq!(
        path.last().copied(),
        Some(target),
        "planner must retry at exact body collision radius when steer margin blocks the goal"
    );
}
