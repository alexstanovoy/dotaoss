//! Pathfinding, body navigation, base exit blockers, tree footprints, blink clearance, hull reach, and Wandering Waters.

use dotaoss_core::DOTA_ID;
use dotaoss_core::cell_is_walkable;
use dotaoss_core::cell_is_water;
use dotaoss_core::map_of;
use dotaoss_core::rules;
use dotaoss_core::rules::GRID_CELLS;
use dotaoss_core::segment_distance_squared;
use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::AbilityId;
use dotaoss_proto::Fixed;
use dotaoss_proto::HeroId;
use dotaoss_proto::ItemId;
use dotaoss_proto::Order;
use dotaoss_proto::Team;
use dotaoss_proto::Vec2;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_scenarios::helpers::find_flat_isolated_tree;
use dotaoss_scenarios::helpers::pt;
use dotaoss_testkit::ARENA_EAST;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::arena_east;
use dotaoss_testkit::arena_offset;
use dotaoss_testkit::dist;
use dotaoss_testkit::fixed;
use dotaoss_testkit::offset;
use std::cell::RefCell;

const RIVER: Vec2 = Vec2::from_ints(7500, 7500);

#[test]
fn movement_turning_building_avoidance_flying_separation_and_directional_move() {
    let (mut s, [hero, ww, small_hero]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::WINTER_WYVERN)
            .offset(0, 200)
            .level(6)
            .learn(AbilityId::ARCTIC_BURN, 1),
        Seat::rad(HeroId::HOODWINK).offset(0, -200),
    ])
    .build();

    // 1. Directional move walks past named point and does not overflow corner-to-corner.
    let open = Vec2::from_ints(5500, 5500);
    s.hero(hero)
        .at(open)
        .face_toward(offset(open, 300, 300))
        .move_direction(offset(open, 80, 80));
    s.advance(1.2.s());
    assert!(dist(s.view(hero).pos, open) > 250.0);
    s.hero(hero).move_direction(Vec2::from_ints(16_000, 16_000));
    s.advance(150.ms());
    assert!(s.is_alive(hero));

    // 2. Building avoidance: normal Move routes around T1; MoveDirection stops against tower hull.
    let t1 = s.unit_view(s.tower(hero, Team::Radiant, 1, 1)).pos;
    let (west_of_t1, east_of_t1) = (offset(t1, -220, 0), offset(t1, 220, 0));
    s.hero(hero)
        .at(west_of_t1)
        .move_to(east_of_t1)
        .until_arrived();
    s.observe(hero).pos.assert_within(
        east_of_t1,
        dotaoss_testkit::Interval::data(
            "Move arrival inside the hero hull",
            Fixed::ZERO..=s.view(hero).bound,
        ),
    );

    s.hero(hero).at(west_of_t1).move_direction(east_of_t1);
    s.advance(2.s());
    assert!(s.view(hero).pos.x < t1.x);

    // 3. Flying (Arctic Burn) flies straight across obstacles.
    s.hero(ww)
        .at(west_of_t1)
        .cast(AbilityId::ARCTIC_BURN)
        .until_cast()
        .move_to(east_of_t1)
        .until_arrived();
    s.observe(ww).pos.assert_within(
        east_of_t1,
        dotaoss_testkit::Interval::data(
            "Move arrival inside the hero hull",
            Fixed::ZERO..=s.view(ww).bound,
        ),
    );

    // 4. Standard (27/24) vs small-hull heroes (18/8) and overlap separation.
    assert_eq!(
        (s.view(hero).collision, s.view(hero).bound),
        (Fixed::from_int(27), Fixed::from_int(24))
    );
    assert_eq!(
        (s.view(small_hero).collision, s.view(small_hero).bound),
        (Fixed::from_int(18), Fixed::from_int(8))
    );
    let sep_spot = Vec2::from_ints(6000, 6000);
    s.hero(hero).at(sep_spot).move_to(offset(sep_spot, -40, 0));
    s.hero(ww)
        .at(offset(sep_spot, 2, 0))
        .move_to(offset(sep_spot, 40, 0));
    s.advance(400.ms());
    assert!(dist(s.view(hero).pos, s.view(ww).pos) >= 40.0);

    let meepo = s.spawn_created_hero(small_hero, HeroId::MEEPO, false, offset(sep_spot, 0, 300));
    assert_eq!(
        (s.unit_view(meepo).collision, s.unit_view(meepo).bound),
        (Fixed::from_int(18), Fixed::from_int(8))
    );
}

#[test]
fn body_navigation_around_waves_blocking_creeps_and_towers() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::PUDGE).at(Vec2::from_ints(12_000, 12_000)),
    ])
    .build();

    for i in 0..4 {
        let _ = s.spawn_demo_melee_creep(rad, Team::Radiant, arena_offset(160, -90 + i * 60));
    }
    let dest = arena_east(420);
    s.hero(rad).move_to(dest).until_arrived_within(6.s());
    s.observe(rad).pos.assert_within(
        dest,
        dotaoss_testkit::Interval::data(
            "Move arrival inside the hero hull",
            Fixed::ZERO..=s.view(rad).bound,
        ),
    );

    let dire_t1 = s.tower(rad, Team::Dire, 1, 1);
    let t1_pos = s.unit_view(dire_t1).pos;
    s.hero(rad)
        .at(offset(t1_pos, -900, -900))
        .attack(dire_t1)
        .until_hit_within(10.s());
}

#[test]
fn blink_dagger_clamps_to_1200_and_aether_lens_extends_to_1400() {
    let (mut s, [rad]) = TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND)
        .level(10)
        .item(ItemId::BLINK_DAGGER)])
    .build();
    let mid = Vec2::from_ints(6500, 6500);
    s.hero(rad)
        .at(mid)
        .face_toward(offset(mid, 500, 500))
        .use_item_on(ItemId::BLINK_DAGGER, offset(mid, 2500, 2500))
        .until_cast();
    // Dota 7.42a clamps to the full blink_range. Both axes truncate 1200 / sqrt(2) to Q16.16.
    let diagonal = |range: i32| {
        let raw = i64::from(Fixed::from_int(range).raw);
        let component = Fixed {
            raw: (raw * raw / 2).isqrt() as i32,
        };
        mid + Vec2 {
            x: component,
            y: component,
        }
    };
    assert_eq!(s.view(rad).pos, diagonal(1200));

    s.hero(rad)
        .item(ItemId::AETHER_LENS)
        .refresh_hero(true, true)
        .at(mid)
        .face_toward(offset(mid, 500, 500))
        .use_item_on(ItemId::BLINK_DAGGER, offset(mid, 2500, 2500))
        .until_cast();
    // Aether Lens adds `cast_range_bonus` 200: 1400.
    assert_eq!(s.view(rad).pos, diagonal(1200 + 200));
}

#[test]
fn time_walk_and_waning_rift_aether_lens_land_at_exact_distances() {
    let (mut s, [fv, puck]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(6)
            .learn(AbilityId::TIME_WALK, 1),
        Seat::rad(HeroId::PUCK)
            .offset(0, 300)
            .level(6)
            .learn(AbilityId::WANING_RIFT, 4)
            .item(ItemId::AETHER_LENS),
    ])
    .build();
    let fv_dest = arena_east(400);
    s.hero(fv)
        .face_toward(fv_dest)
        .cast_on(AbilityId::TIME_WALK, fv_dest);
    s.wait_until(1.s(), "Time Walk lands at 400u", |s| {
        dist(s.view(fv).pos, fv_dest) <= 20.0 && !s.view(fv).is_forced_moving()
    });
    let pk_dest = arena_offset(500, 300);
    s.hero(puck)
        .face_toward(pk_dest)
        .cast_on(AbilityId::WANING_RIFT, pk_dest)
        .until_cast();
    s.observe(puck).pos.assert_eq(pk_dest);
}

#[test]
fn wandering_waters_downstream_grants_move_speed_bonus() {
    let (mut s, [axe, _]) = TestServer::arena_duel(HeroId::AXE, HeroId::SVEN);
    let base_ms = s.view(axe).move_speed;
    let statics = s.session(axe).statics().clone();
    let terrain = statics.terrain();
    let streams = dotaoss_core::map_of(dotaoss_proto::MapId(0)).water_streams;
    let spot = (0..GRID_CELLS)
        .flat_map(|cy| (0..GRID_CELLS).map(move |cx| (cx, cy)))
        .find_map(|(cx, cy)| {
            let p = Vec2::from_ints(cx as i32 * 64 + 32, cy as i32 * 64 + 32);
            let in_stream = (p.x.to_int() < 3500 && p.y.to_int() > 11_000)
                || (p.x.to_int() > 14_500 && p.y.to_int() < 6500);
            let cell = terrain[cy * GRID_CELLS + cx];
            // Dota's Wandering Waters flow only inside a stream's tube, not on every river cell.
            let flows = dotaoss_core::stream_dir(streams, p, cell_is_water(cell)).is_some();
            (in_stream && cell_is_walkable(cell) && flows).then_some(p)
        })
        .expect("walkable side-lane water cell in a stream");
    s.hero(axe).at(spot);
    let mut max_ms = base_ms;
    for (dx, dy) in [
        (400, 0),
        (300, 300),
        (0, 400),
        (-300, 300),
        (-400, 0),
        (-300, -300),
        (0, -400),
        (300, -300),
    ] {
        s.hero(axe).face_toward(offset(spot, dx, dy));
        s.advance(100.ms());
        max_ms = max_ms.max(s.view(axe).move_speed);
    }
    assert!(max_ms >= base_ms + Fixed::from_int(50));
}

#[test]
fn side_graze_slides_past_unit_and_follow_stops_around_100u() {
    let (mut s, [axe, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .facing(offset(RIVER, 500, 0)),
        Seat::rad(HeroId::SVEN).at(offset(RIVER, 14, 53)),
        Seat::dire(HeroId::LINA).at(Vec2::from_ints(15_000, 15_000)),
    ])
    .build();
    let x0 = s.view(axe).pos.x;
    s.hero(axe).move_to(offset(RIVER, 500, 0));
    s.advance(67.ms());
    assert!(s.view(axe).pos.x > x0 + Fixed::from_int(5));

    s.hero(axe).at(ARENA_WEST);
    s.hero(sven).at(arena_east(400));
    let sven_id = s.view(sven).id;
    s.hero(axe).order(Order::Move {
        target: dotaoss_proto::NavTarget::Unit(sven_id),
    });
    s.advance(3.s());
    assert!((s.view(sven).pos.x - s.view(axe).pos.x).to_int().abs() >= 85);
}

#[test]
fn iron_branch_tree_footprint_and_overlap_push() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).items([ItemId::IRON_BRANCH; 2]),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    let tree_spot = arena_offset(32, 24);
    s.hero(axe)
        .at(offset(tree_spot, -120, 68))
        .use_item_on(ItemId::IRON_BRANCH, tree_spot)
        .until_cast();
    assert!(!s.view_of(axe).as_view().planted_trees.is_empty());
    let goal = offset(tree_spot, 0, 68);
    s.hero(axe).move_to(goal);
    s.wait_within_timeout(axe, goal, 10, 2.s());

    s.hero(axe).at(arena_offset(-400, 0)).refresh();
    let before = s.view(axe).pos;
    s.hero(axe)
        .use_item_on(ItemId::IRON_BRANCH, offset(before, 20, 0))
        .until_cast();
    assert_ne!(s.view(axe).pos, before);
}

#[test]
fn blink_dagger_finds_clear_space_radially_around_blocked_tree() {
    let (mut s, [axe, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item(ItemId::BLINK_DAGGER),
        Seat::rad(HeroId::SVEN).at(ARENA_WEST),
        Seat::dire(HeroId::LINA).at(ARENA_EAST),
    ])
    .build();
    let (_, tree) = find_flat_isolated_tree(&s, axe, 250);
    s.hero(axe).at(offset(tree, -600, 0));
    s.hero(sven).at(offset(tree, -96, 0));
    s.hero(axe)
        .use_item_on(ItemId::BLINK_DAGGER, tree)
        .until_cast();
    s.observe(axe).pos.assert_within(
        tree,
        dotaoss_testkit::Interval::data(
            "tree footprint plus hero hull, rounded up to a walk cell",
            Fixed::ZERO
                ..=Fixed::from_int(
                    dotaoss_core::rules::TREE_RADIUS + dotaoss_core::rules::WALK_CELL_SIZE,
                ) + s.view(axe).collision,
        ),
    );
}

const BASE_GATES: [(Vec2, bool, Team); 4] = [
    (Vec2::from_ints(1523, 6287), false, Team::Radiant),
    (Vec2::from_ints(16576, 11648), false, Team::Dire),
    (Vec2::from_ints(5771, 1741), true, Team::Radiant),
    (Vec2::from_ints(12160, 16512), true, Team::Dire),
];

fn assert_outside_enemy_field(centre: Vec2, vertical: bool, previous: Vec2, next: Vec2) {
    for i in -7..=7 {
        let off = if vertical {
            pt(0, i * 25)
        } else {
            pt(i * 25, 0)
        };
        assert!(
            segment_distance_squared(centre + off, previous, next)
                >= rules::units(rules::HERO_COLLISION + 24).squared_raw(),
            "enemy crossed field {centre:?}: {previous:?} -> {next:?}"
        );
    }
}

#[test]
fn real_seats_walk_allied_base_exits_and_never_walk_through_enemy_fields() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .immortal_structures(true)
        .immortal_heroes(true)
        .day()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.start_game();

    let map = map_of(DOTA_ID);
    let homes = [
        dotaoss_core::fountain_landing_aim(map, Team::Radiant),
        dotaoss_core::fountain_landing_aim(map, Team::Dire),
    ];

    for (centre, vertical, owner) in BASE_GATES {
        let across = if vertical { pt(70, 0) } else { pt(0, 70) };
        let (start, finish) = (centre - across, centre + across);

        for (seat, team) in [(rad, Team::Radiant), (dire, Team::Dire)] {
            s.hero(rad).at(homes[0]);
            s.hero(dire).at(homes[1]);
            s.hero(seat).at(start);
            assert!(s.view(seat).pos.within(start, rules::units(2)));

            let (prev, reached) = (RefCell::new(s.view(seat).pos), RefCell::new(false));
            s.hero(seat).move_to(finish);
            let _ = s.wait_until_opt(6.s(), |s| {
                let at = s.view(seat).pos;
                if team != owner {
                    assert_outside_enemy_field(centre, vertical, *prev.borrow(), at);
                }
                *prev.borrow_mut() = at;
                if at.within(finish, rules::units(10)) {
                    *reached.borrow_mut() = true;
                }
                team == owner && *reached.borrow()
            });
            if team == owner {
                assert!(*reached.borrow(), "allied {team:?} crossed {centre:?}");
            }
        }
    }
}

/// Storm Bolt (`AbilityCastRange` 600) on Pudge 900 away, Sven walking 325/30 per tick: Dota
/// casts 281.7 east of the start, 618.3 from Pudge (the first tick inside a reach between 618.3 and 629.2);
/// DotaOSS adds both hulls to the range and casts from 640 (260 east of the start), two ticks early.
#[test]
fn dotaoss_bug_unit_target_cast_starts_from_too_far_away() {
    let (mut s, [sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(ARENA_WEST)
            .learn(Ab::STORM_BOLT, 1),
        Seat::dire(HeroId::PUDGE).at(arena_east(900)),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(sven).cast_on(Ab::STORM_BOLT, pudge).until_cast();
    // 26 steps of 325/30.
    let step = dotaoss_proto::Fixed::from_ratio(325, 30);
    s.observe(sven).pos.assert_eq(Vec2 {
        x: ARENA_WEST.x + dotaoss_proto::Fixed { raw: step.raw * 26 },
        y: ARENA_WEST.y,
    });
}

/// The same cast at a small-hull target (Phantom Lancer, `DOTA_HULL_SIZE_SMALL`, radius 8) tells
/// the target's hull from the caster's: the reach is 600 + 8, so Sven walks 27 steps of 325/30 to
/// 292.5 east of the start, 607.5 from Lancer (the caster's hull would stop him at 26 steps, both
/// hulls at 25). Derived from the rule the case above verifies; not yet run in Dota.
#[test]
fn unit_target_cast_reaches_to_a_small_targets_hull() {
    let (mut s, [sven, lancer]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(ARENA_WEST)
            .learn(Ab::STORM_BOLT, 1),
        Seat::dire(HeroId::PHANTOM_LANCER).at(arena_east(900)),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(sven).cast_on(Ab::STORM_BOLT, lancer).until_cast();
    // 27 steps of 325/30.
    let step = dotaoss_proto::Fixed::from_ratio(325, 30);
    s.observe(sven).pos.assert_eq(Vec2 {
        x: ARENA_WEST.x + dotaoss_proto::Fixed { raw: step.raw * 27 },
        y: ARENA_WEST.y,
    });
}

/// A Blink Dagger landing where a hero's hull overlaps closed ground: Dota puts the hero on the
/// nearest spot it fits (`FindClearSpaceForUnit`), DotaOSS keeps the aimed point. Aimed at
/// (8000, 5000), next to the cliff ring at (7808..8064, 4800..5056), Dota lands the hero at
/// (8032, 5024), where its clear-space search puts it (Dota 7.42a build 6997); DotaOSS leaves the
/// hero at the aim.
#[test]
fn dotaoss_bug_blink_onto_a_cliff_edge_keeps_the_hull_overlapping_it() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE)
        .at(Vec2::from_ints(8400, 4384))
        .item(ItemId::BLINK_DAGGER)
        .passive()])
    .build();
    s.hero(axe)
        .use_item_on(ItemId::BLINK_DAGGER, Vec2::from_ints(8000, 5000))
        .until_cast();
    s.advance(100.ms());
    s.observe(axe).pos.assert_eq(Vec2::from_ints(8032, 5024));
}

/// The same with a tree: aimed at (8250, 5000), 8 units above the tree at (8192, 4928) whose
/// GridNav square spans (8128..8256, 4864..4992). Dota resolves the overlap. DotaOSS leaves it at the aim,
/// overlapping the tree.
#[test]
fn dotaoss_bug_blink_next_to_a_tree_keeps_the_hull_overlapping_it() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE)
        .at(Vec2::from_ints(8400, 4384))
        .item(ItemId::BLINK_DAGGER)
        .passive()])
    .build();
    s.hero(axe)
        .use_item_on(ItemId::BLINK_DAGGER, Vec2::from_ints(8250, 5000))
        .until_cast();
    s.advance(100.ms());
    // The nearest point on the blocked square must be outside the open
    // 24-unit hull. The search may select either adjacent clear cell.
    let landing = s.observe(axe).pos;
    landing.assert_outside(
        Vec2::from_ints(8250, 4992),
        fixed!(24) - dotaoss_proto::Fixed::from_ratio(1, 65536),
    );
    landing.assert_within(
        Vec2::from_ints(8250, 5000),
        dotaoss_testkit::Interval::data(
            "adjacent clear GridNav cell",
            dotaoss_proto::Fixed::ZERO..=fixed!(64),
        ),
    );
}

/// Dota 7.42a grants no Wandering Waters speed at this riverbank position, (8300, 5000), the
/// nearest spot to the first probe's (8260, 5000) where Dota leaves a hero. `DotaOSS` gives Axe
/// the full downstream bonus because `crates/dotaoss_core/src/terrain.rs:97` expands the stream
/// by an extra 384 units in water. Bug class: map stream coverage.
#[test]
fn dotaoss_bug_wandering_waters_speed_stays_inside_stream() {
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE)
        .at(Vec2::from_ints(8300, 5000))
        .passive()])
    .build();
    s.advance(500.ms());
    s.hero(axe).face_toward(Vec2::from_ints(8300, 4800));
    s.advance(330.ms());
    s.observe(axe).move_speed.assert_eq(fixed!(315));
}

/// Wandering Waters adds its bonus after percentage slows. An east-facing unit at
/// (8500, 5000), in the river's stream, gets 150 * ((cos - 0.1) / 0.8) = 48.5586 from the stream segment (160, -416)
/// (cos = 160 / |(160, -416)|), so Pudge under Chain Frost (65%) moves 280 * 0.35 + 48.5586 =
/// 146.5586; Dota reports 146.55859. DotaOSS slows the bonus too and rounds it to whole units
/// (114.8 = (280 + 48) * 0.35). The tolerance is float rounding only.
#[test]
fn dotaoss_bug_wandering_waters_bonus_is_added_after_percentage_slows() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [lich, pudge]) = TestServer::arena([
        Seat::rad(HeroId::LICH)
            .at(Vec2::from_ints(8300, 5000))
            .level(6)
            .learn(Ab::CHAIN_FROST, 1)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .at(Vec2::from_ints(8500, 5000))
            .facing(Vec2::from_ints(9500, 5000))
            .passive(),
    ])
    .build();
    s.advance(500.ms());
    s.hero(lich)
        .cast_on(Ab::CHAIN_FROST, pudge)
        .until_damage_on(pudge);
    s.advance(100.ms());
    // Exact Q16.16 check: 280 * 0.35 + stream bonus from segment (160, -416).
    s.observe(pudge)
        .move_speed
        .assert_in(dotaoss_testkit::Interval::data(
            "280 * 0.35 + 150 * ((160 / |(160, -416)| - 0.1) / 0.8) Q16.16 rounding",
            fixed!(146.5585)..=fixed!(146.5587),
        ));
}

/// Live 7029: a player-controlled hero ordered `MoveToPosition` onto a stationary lane creep
/// walks straight up to the `bound + bound + 1` Hero-Creep separation boundary:
/// - Standard hero (bound 24, Axe) into Melee Creep (bound 16): live 7029 stops at `41u`
///   (`dotaoss` stops at `85u`, `+44u` short).
/// - Standard hero (bound 24, Sven) into Ranged Creep (bound 8): live 7029 stops at `33u`
///   (`dotaoss` stops at `51u`, `+18u` short).
/// - Small hero (bound 8, Monkey King) into Melee Creep (bound 16): live 7029 stops at `25u`
///   (`dotaoss` stops at `50u`, `+25u` short).
///
/// `Body::separation_distance` (`game/bodies.rs:40`) already models the `bound + bound` formula
/// (`40/32/24u`), but `walk.rs::round_plan` / `walk_nowhere` (`game/systems/walk.rs:1254`)
/// rasterizes stationary creeps onto the 64u GridNav grid as structures and terminates the route
/// short of the actual body separation boundary.
#[test]
#[ignore = "pv3 RED: R4-096 Hero walking into stationary lane creep stops at 85/51/50u in walk.rs instead of live 41/33/25u bound+bound+1 (walk.rs:1254)"]
fn hero_creep_move_to_stops_at_live_bound_separation() {
    use dotaoss_proto::{CreepTier, UnitKind};
    use dotaoss_testkit::Interval;

    let axe_creep_pos = arena_offset(200, 0);
    let sven_creep_pos = arena_offset(200, 200);
    let mk_creep_pos = arena_offset(200, -200);

    let (mut s, [axe, sven, mk]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(arena_offset(0, 0))
            .facing(axe_creep_pos)
            .passive(),
        Seat::rad(HeroId::SVEN)
            .at(arena_offset(0, 200))
            .facing(sven_creep_pos)
            .passive(),
        Seat::rad(HeroId::MONKEY_KING)
            .at(arena_offset(0, -200))
            .facing(mk_creep_pos)
            .passive(),
    ])
    .build();

    let _melee_axe = s.spawn_demo_lane_creep(
        axe,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        axe_creep_pos,
    );
    let _ranged_sven = s.spawn_demo_lane_creep(
        sven,
        Team::Radiant,
        UnitKind::CreepRanged,
        CreepTier::Normal,
        sven_creep_pos,
    );
    let _melee_mk = s.spawn_demo_lane_creep(
        mk,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        mk_creep_pos,
    );
    s.advance(100.ms());

    s.hero(axe).move_to(axe_creep_pos);
    s.hero(sven).move_to(sven_creep_pos);
    s.hero(mk).move_to(mk_creep_pos);
    s.advance(1.5.s());

    // Live 7029 stops at 41u (24 + 16 + 1), 33u (24 + 8 + 1), and 25u (8 + 16 + 1).
    let axe_pos = s.observe(axe).pos;
    axe_pos.assert_outside(axe_creep_pos, fixed!(39));
    axe_pos.assert_within(
        axe_creep_pos,
        Interval::data(
            "Axe (bound 24) vs Melee Creep (bound 16) stops at 41u",
            fixed!(0)..=fixed!(43),
        ),
    );

    let sven_pos = s.observe(sven).pos;
    sven_pos.assert_outside(sven_creep_pos, fixed!(31));
    sven_pos.assert_within(
        sven_creep_pos,
        Interval::data(
            "Sven (bound 24) vs Ranged Creep (bound 8) stops at 33u",
            fixed!(0)..=fixed!(35),
        ),
    );

    let mk_pos = s.observe(mk).pos;
    mk_pos.assert_outside(mk_creep_pos, fixed!(23));
    mk_pos.assert_within(
        mk_creep_pos,
        Interval::data(
            "Monkey King (bound 8) vs Melee Creep (bound 16) stops at 25u",
            fixed!(0)..=fixed!(27),
        ),
    );
}

/// Finds a clean map cliff: a walkable highground plateau cell (`tier_high > tier_low`) with
/// open ground leading up to a blocked cliff edge (zero trees blocking the approach), and walkable
/// lowground across the cliff at ~725u (`near`), ~780u (`mid`), and ~1035u (`far`).
/// Returns `(high, near, mid, far, high_tier, (dx, dy))`.
fn find_highground_cliff_pair(
    s: &TestServer,
    seat: dotaoss_testkit::SeatHandle,
) -> (Vec2, Vec2, Vec2, Vec2, u8, (i32, i32)) {
    let statics = s.session(seat).statics().clone();
    let terrain = statics.terrain();
    let trees = statics.trees();
    let cell_of = |cx: usize, cy: usize| terrain[cy * GRID_CELLS + cx];
    let center = |cx: usize, cy: usize| Vec2::from_ints(cx as i32 * 64 + 32, cy as i32 * 64 + 32);
    let tree_free = |p: Vec2, pad: i32| trees.iter().all(|&t| !p.within(t, rules::units(pad)));

    // Search near the center of the playable map (river / jungle / base cliffs, not outer void).
    let dirs: [(i32, i32); 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];
    for cy in 80..GRID_CELLS - 80 {
        for cx in 80..GRID_CELLS - 80 {
            let cliff_edge = cell_of(cx, cy);
            if cell_is_walkable(cliff_edge) {
                continue;
            }
            for (dx, dy) in dirs {
                let (px, py) = (-dy, dx);
                // Blocked cliff wall at least 3 cells wide perpendicular to approach.
                if (-1..=1).any(|k| {
                    let wx = (cx as i32 + k * px) as usize;
                    let wy = (cy as i32 + k * py) as usize;
                    cell_is_walkable(cell_of(wx, wy))
                }) {
                    continue;
                }
                // Highground plateau 3 cells behind the cliff edge, with clear cells up to the edge.
                let high_cx = (cx as i32 - 3 * dx) as usize;
                let high_cy = (cy as i32 - 3 * dy) as usize;
                let high_tier = dotaoss_core::cell_tier(cell_of(high_cx, high_cy));
                if high_tier == 0 {
                    continue;
                }
                if !(1..=4).all(|step| {
                    (-1..=1).all(|side| {
                        let x = (cx as i32 - step * dx + side * px) as usize;
                        let y = (cy as i32 - step * dy + side * py) as usize;
                        let c = cell_of(x, y);
                        cell_is_walkable(c) && dotaoss_core::cell_tier(c) == high_tier
                    })
                }) {
                    continue;
                }
                let high = center(high_cx, high_cy);
                let edge_approach = center((cx as i32 - dx) as usize, (cy as i32 - dy) as usize);
                let near = offset(high, dx * 725, dy * 725);
                let mid = offset(high, dx * 780, dy * 780);
                let far = offset(high, dx * 1035, dy * 1035);
                let cell_coords = |p: Vec2| {
                    let x = p.x.to_int() / 64;
                    let y = p.y.to_int() / 64;
                    (x >= 20
                        && y >= 20
                        && (x as usize) < GRID_CELLS - 20
                        && (y as usize) < GRID_CELLS - 20)
                        .then_some((x as usize, y as usize))
                };
                let (Some(near_c), Some(mid_c), Some(far_c)) =
                    (cell_coords(near), cell_coords(mid), cell_coords(far))
                else {
                    continue;
                };
                if !cell_is_walkable(cell_of(near_c.0, near_c.1))
                    || !cell_is_walkable(cell_of(mid_c.0, mid_c.1))
                    || !cell_is_walkable(cell_of(far_c.0, far_c.1))
                {
                    continue;
                }
                let near_tier = dotaoss_core::cell_tier(cell_of(near_c.0, near_c.1));
                let mid_tier = dotaoss_core::cell_tier(cell_of(mid_c.0, mid_c.1));
                let far_tier = dotaoss_core::cell_tier(cell_of(far_c.0, far_c.1));
                if near_tier >= high_tier || mid_tier >= high_tier || far_tier >= high_tier {
                    continue;
                }
                // Guarantee `far` cannot be reached from any cell on `high_tier` (within 700u),
                // so Case 1B must genuinely route down a ramp to lower ground.
                let far_radius_cells = 11usize; // 11 * 64 = 704u > Flux reach (649u)
                let any_high_near_far = (far_c.1.saturating_sub(far_radius_cells)
                    ..=(far_c.1 + far_radius_cells).min(GRID_CELLS - 1))
                    .any(|y| {
                        (far_c.0.saturating_sub(far_radius_cells)
                            ..=(far_c.0 + far_radius_cells).min(GRID_CELLS - 1))
                            .any(|x| {
                                let c = cell_of(x, y);
                                cell_is_walkable(c)
                                    && dotaoss_core::cell_tier(c) >= high_tier
                                    && center(x, y).within(far, rules::units(700))
                            })
                    });
                if any_high_near_far {
                    continue;
                }
                // Ensure no trees block the highground approach or lowground target spots.
                if !tree_free(high, 100)
                    || !tree_free(edge_approach, 100)
                    || !tree_free(near, 80)
                    || !tree_free(mid, 80)
                    || !tree_free(far, 80)
                {
                    continue;
                }
                return (high, near, mid, far, high_tier, (dx, dy));
            }
        }
    }
    panic!("expected a tree-free highground cliff above walkable lowground on the Dota map");
}

#[test]
fn highground_cliff_edge_cast_and_attack_approach_without_routing_down_ramp() {
    let (mut s, [aw, scout, foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .skills(&[(Ab::FLUX, 1), (Ab::SPARK_WRAITH, 1)]),
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::AXE).level(12).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let (high, near, mid, far, high_tier, (dx, dy)) = find_highground_cliff_pair(&s, aw);
    let statics = s.session(aw).statics().clone();
    let terrain = statics.terrain();
    let tier_at = |p: Vec2| {
        let cx = (p.x.to_int() / 64) as usize;
        let cy = (p.y.to_int() / 64) as usize;
        dotaoss_core::cell_tier(terrain[cy * GRID_CELLS + cx])
    };
    let lateral_drift = |a: Vec2, b: Vec2| {
        let (px, py) = (-dy, dx);
        ((b.x - a.x).to_int() * px + (b.y - a.y).to_int() * py).abs()
    };

    // Keep lowground scout for vision so highground Arc Warden sees the lowground target.
    s.hero(scout).at(near).hold();

    // Case 1A: Arc Warden Flux (cast range 625 + 24 target hull = 649) on enemy 725u across
    // the cliff. Hero stays on highground, steps minimally (~80..120u) to the cliff edge,
    // and casts across the cliff instead of routing around down the ramp.
    s.hero(aw).at(high).face_toward(near).hold();
    s.hero(foe).at(near).hold();
    s.advance(100.ms());
    s.hero(aw).cast_on(Ab::FLUX, foe).until_cast();
    let cast_pos = s.view(aw).pos;
    assert_eq!(
        tier_at(cast_pos),
        high_tier,
        "Arc Warden must remain on highground when Flux is reachable from the cliff edge"
    );
    assert!(
        dist(high, cast_pos) < 180.0,
        "Arc Warden should walk minimally (~90u) to the cliff edge, moved {:.1}u ({high:?} -> {cast_pos:?})",
        dist(high, cast_pos)
    );
    assert!(
        lateral_drift(high, cast_pos) < 40,
        "Arc Warden should step straight toward the cliff edge without detouring to a ramp: {high:?} -> {cast_pos:?}"
    );
    assert!(
        s.view(foe).has_effect(dotaoss_proto::EffectId::FLUX_DEBUFF),
        "Flux must land on lowground target across the cliff"
    );

    // Case 1B: Target 1035u across (unreachable even from the cliff edge ~875u > 649u).
    // Arc Warden must route around and descend the ramp onto lower ground to cast Flux.
    s.advance(7.s());
    s.hero(aw).refresh_hero(true, true).at(high).hold();
    s.hero(foe).refresh_hero(true, true).at(far).hold();
    s.hero(scout).at(far).hold();
    s.advance(100.ms());
    assert!(
        !s.view(foe).has_effect(dotaoss_proto::EffectId::FLUX_DEBUFF),
        "control: Flux debuff cleared before Case 1B"
    );
    s.hero(aw).cast_on(Ab::FLUX, foe);
    s.wait_until(20.s(), "Arc Warden walks down ramp and casts Flux", |srv| {
        srv.view(foe)
            .has_effect(dotaoss_proto::EffectId::FLUX_DEBUFF)
    });
    let ramp_cast_pos = s.view(aw).pos;
    assert!(
        tier_at(ramp_cast_pos) < high_tier,
        "unreachable-from-cliff Flux must route down the ramp onto lower ground, got {ramp_cast_pos:?} (tier {})",
        tier_at(ramp_cast_pos)
    );

    // Case 2: Point-target ability (Lina Light Strike Array, 700 cast range) aimed across the cliff
    // at `mid` (780u away) walks minimally on highground to the cliff edge and casts without
    // routing down the ramp.
    let (mut s2, [lina, scout2, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 1)
            .item(ItemId::DAGON),
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::AXE).level(12).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(scout2).at(mid).hold();
    s2.hero(foe2).at(mid).hold();
    s2.hero(lina).at(high).face_toward(mid).hold();
    s2.advance(100.ms());
    s2.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, mid)
        .until_cast();
    let lina_pos = s2.view(lina).pos;
    assert_eq!(
        tier_at(lina_pos),
        high_tier,
        "point-target cast across cliff must stay on highground, got {lina_pos:?}"
    );
    assert!(
        dist(high, lina_pos) < 180.0,
        "point-target cast across cliff should walk minimally to cliff edge, moved {:.1}u",
        dist(high, lina_pos)
    );

    // Case 3: Ranged attack approach (Lina 670 attack range + hulls = 718, target at 780u away)
    // walks minimally to the cliff edge on highground and launches the attack without walking down
    // the ramp.
    s2.hero(foe2).at(mid).hold();
    s2.hero(lina).at(high).face_toward(mid).hold();
    s2.advance(100.ms());
    s2.hero(lina).attack(foe2).until_hit_on(foe2);
    let atk_pos = s2.view(lina).pos;
    assert_eq!(
        tier_at(atk_pos),
        high_tier,
        "ranged attack across cliff must stay on highground, got {atk_pos:?}"
    );
    assert!(
        dist(high, atk_pos) < 180.0,
        "ranged attack across cliff should walk minimally to cliff edge, moved {:.1}u",
        dist(high, atk_pos)
    );

    // Case 4: Targeted item use (Dagon 700 cast range + 24 hull = 724, target at 780u away)
    // walks minimally to the cliff edge on highground and casts across the cliff.
    s2.hero(foe2).at(mid).hold();
    s2.hero(lina).at(high).face_toward(mid).hold();
    s2.advance(100.ms());
    let dagon_mark = s2.checkpoint();
    s2.hero(lina).use_item_on(ItemId::DAGON, foe2).until_cast();
    let item_pos = s2.view(lina).pos;
    assert_eq!(
        tier_at(item_pos),
        high_tier,
        "targeted item cast across cliff must stay on highground, got {item_pos:?}"
    );
    assert!(
        dist(high, item_pos) < 180.0,
        "targeted item cast across cliff should walk minimally to cliff edge, moved {:.1}u",
        dist(high, item_pos)
    );
    s2.observe_damage_since(dagon_mark, foe2)
        .by_item(ItemId::DAGON)
        .assert_gt(0);
}
