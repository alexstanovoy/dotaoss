//! Focused Dota 7.42 simulator fidelity tests for Wave F1:
//! - #1 + #14: Blink Dagger (and upgrades) full 1200u clamp (no 960 overshoot) + facing update
//! - #2: Hero–Creep bound-radius separation (40u melee/flag/siege, 32u ranged) vs 54/72/36
//! - #3: Teleport multi-TP penalty (+2.0s / +0.5s), Outpost 4.0s base, Fountain & BoT exemption
//! - #4: Stationary move-start facing cone ~115° (20_860 brads) vs 11.5° attack/cast cone
//! - #5: Tree collision radius 64u (88–91u hero–tree wall) with passable 1-cell forest lanes
//! - #6: Pudge Meat Hook 50.0u front landing offset
//! - #9: Force Staff (600u/0.50s), Hurricane Pike (600u/0.50s ally, 425u/0.20s bilateral enemy), BoT
//! - #10: Hero initial spawn & fountain respawn facing (45° Radiant / 225° Dire)
//! - #12: Sven Scepter Storm Hammer ~142u short landing offset along approach direction

use dotaoss_core::{MELEE_CREEP, RANGED_CREEP};
use dotaoss_proto::{Fixed, HeroId, Team, Vec2};

use crate::game::{UnitOrder, World};

use super::support::{seat_hero, seated_hero};

#[test]
fn idle_march_hashes_identically_to_its_waypoint_and_nonzero_off_lane_differs() {
    use crate::engine::{Fnv, StateHash};
    use crate::game::March;

    let hash_u16 = |v: u16| {
        let mut h = Fnv::new();
        v.state_hash(&mut h);
        h.done()
    };
    let hash_march = |m: March| {
        let mut h = Fnv::new();
        m.state_hash(&mut h);
        h.done()
    };
    let idle = March {
        next: 7,
        off_lane_ticks: 0,
    };
    let off = March {
        next: 7,
        off_lane_ticks: 1,
    };
    assert_eq!(hash_march(idle), hash_u16(7));
    assert_ne!(hash_march(off), hash_march(idle));
}

fn dense_walk() -> (World, Vec<crate::game::Entity>) {
    let mut world = World::new(&crate::KITS);
    let start = Vec2::from_ints(5000, 5000);
    let hero = seated_hero(&mut world, start, HeroId::PUDGE);
    let mut bodies = vec![hero];
    for index in 0..32 {
        let kind = if index % 2 == 0 {
            &MELEE_CREEP
        } else {
            &RANGED_CREEP
        };
        let at = start + Vec2::from_ints(index % 8 * 12, index / 8 * 12);
        let creep = world.spawn_unit(kind, Team::Radiant, at);
        world.set_order(creep, UnitOrder::Stand);
        bodies.push(creep);
    }
    world.settle();
    world.set_order(
        hero,
        UnitOrder::Move {
            pos: start + Vec2::from_ints(450, 40),
        },
    );
    (world, bodies)
}

#[test]
fn warm_walk_matches_cold_scratch_through_dense_hero_creep_separation() {
    let (mut warm, bodies) = dense_walk();
    let mut cold = warm.clone();
    let overlap = bodies[0];
    let start = warm.pos(overlap);
    for _ in 0..24 {
        *cold.bodies = crate::game::BodyIndex::empty();
        cold.body_scratch = Vec::new();
        cold.local_scratch.reset();
        cold.extra_scratch = Vec::new();
        *cold.entity_scratch = crate::game::carriers::EntityScratch::new();
        cold.separation_scratch = Vec::new();
        cold.slide_scratch = Vec::new();
        cold.plan_scratch = Vec::new();
        cold.route_scratch = crate::game::Route::none();
        cold.barrier_scratch = Vec::new();
        cold.planner = crate::game::Planner::new();
        warm.step();
        cold.step();
        for &body in &bodies {
            assert_eq!(
                warm.pos(body),
                cold.pos(body),
                "tick {}, {body:?}",
                warm.tick
            );
        }
        assert_eq!(warm.hash(), cold.hash(), "tick {}", warm.tick);
        if warm.tick == 1 {
            assert_ne!(
                warm.pos(overlap),
                start,
                "the overlap must push the walking hero"
            );
        }
    }
}

fn fissure_world() -> (World, crate::game::Entity) {
    let mut world = World::new(&crate::KITS);
    let shaker = seated_hero(&mut world, Vec2::from_ints(4600, 5000), HeroId::EARTHSHAKER);
    let mover = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(4990, 5000));
    world.fissures.push(crate::game::Fissure {
        caster: shaker,
        team: Team::Radiant,
        source: dotaoss_proto::AbilityId::FISSURE,
        start: Vec2::from_ints(5000, 4800),
        end: Vec2::from_ints(5000, 5200),
        wall_radius: 24,
        expires_at: 500,
        shard: false,
    });
    (world, mover)
}

#[test]
fn fissure_clear_blocks_cross_wall_and_end_cap_plunge_tunneling() {
    let (world, mover) = fissure_world();
    let obs = world.walking_obstacles(mover, &[]);
    let rad = Fixed::from_int(24);
    assert!(
        !obs.fissure_clear(
            Vec2::from_ints(4990, 5000),
            Vec2::from_ints(5030, 5000),
            rad
        ),
        "crossing from negative side to positive side of Fissure wall must be blocked"
    );
    assert!(
        !obs.fissure_clear(
            Vec2::from_ints(5010, 5000),
            Vec2::from_ints(4970, 5000),
            rad
        ),
        "crossing from positive side to negative side of Fissure wall must be blocked"
    );
    assert!(
        !obs.fissure_clear(
            Vec2::from_ints(5000, 5210),
            Vec2::from_ints(5000, 5180),
            rad
        ),
        "moving deeper into Fissure from endpoint cap must be blocked"
    );
}

#[test]
fn fissure_clear_allows_same_side_centerline_and_end_cap_outward_escape() {
    let (world, mover) = fissure_world();
    let obs = world.walking_obstacles(mover, &[]);
    let rad = Fixed::from_int(24);
    assert!(
        obs.fissure_clear(
            Vec2::from_ints(4990, 5000),
            Vec2::from_ints(4970, 5000),
            rad
        ),
        "escaping outward on the same side of Fissure wall must be allowed"
    );
    assert!(
        obs.fissure_clear(
            Vec2::from_ints(5000, 5000),
            Vec2::from_ints(5030, 5000),
            rad
        ),
        "escaping outward from exact centerline must be allowed"
    );
    assert!(
        obs.fissure_clear(
            Vec2::from_ints(4970, 5000),
            Vec2::from_ints(4960, 5040),
            rad
        ),
        "diagonal step on same side moving strictly away from wall must be allowed"
    );
    assert!(
        obs.fissure_clear(
            Vec2::from_ints(5000, 5210),
            Vec2::from_ints(5000, 5235),
            rad
        ),
        "escaping radially away from Fissure endpoint cap must be allowed"
    );
    assert!(
        obs.fissure_clear(
            Vec2::from_ints(4990, 5210),
            Vec2::from_ints(5010, 5230),
            rad
        ),
        "stepping outward past Fissure endpoint cap across extended line must be allowed"
    );
}

#[test]
fn dead_and_banished_units_excluded_from_bodies_and_narrow_hull_bound_queried() {
    let mut world = World::new(&crate::KITS);
    let hero = seated_hero(&mut world, Vec2::from_ints(5000, 5000), HeroId::PUDGE);
    let dead_creep = world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5035, 5000));
    world.health.get_mut(dead_creep).unwrap().hp = Fixed::ZERO;

    let banished = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(5000, 5040));
    world.settle();
    world.health.get_mut(dead_creep).unwrap().hp = Fixed::ZERO;
    world.stats.get_mut(banished).unwrap().out_of_world = true;
    world.lay_bodies();

    assert_eq!(
        world.body_in_the_way(
            hero,
            Vec2::from_ints(5000, 5000),
            Vec2::from_ints(5025, 5000)
        ),
        None,
        "dead unit with hp == 0 must not block movement in BodyIndex"
    );
    assert_eq!(
        world.body_in_the_way(
            hero,
            Vec2::from_ints(5000, 5000),
            Vec2::from_ints(5000, 5025)
        ),
        None,
        "out-of-world banished unit must not block movement in BodyIndex"
    );

    // Narrow collision radius (8u) with larger bound radius (24u): BodyIndex::near(at, 0)
    // has pad = 32u, so at distance 48u (32 + 8 = 40 < 48 <= 32 + 24 = 56) it must still find
    // the body via its bound radius!
    let mut index = crate::game::BodyIndex::empty();
    let narrow = crate::game::Body {
        entity: hero,
        at: Vec2::from_ints(5048, 5000),
        radius: Fixed::from_int(8),
        bound: Fixed::from_int(24),
        is_hero: true,
        is_creep: false,
        fixed: false,
        stationary: true,
    };
    index.lay(&[narrow]);
    let mut hits = 0;
    index.near(Vec2::from_ints(5000, 5000), Fixed::ZERO, |_| hits += 1);
    assert_eq!(
        hits, 1,
        "BodyIndex::near must include bodies within pad + max(radius, bound)"
    );
}

#[test]
fn an_unfinished_turn_is_over_once_its_body_is_set_facing_elsewhere() {
    use crate::game::Turn;
    use dotaoss_proto::Angle;

    let mut f = super::support::HeroTestFixture::new(HeroId::AXE, 4_000);
    let [left_at, elsewhere, heading] = [0, 8_192, 32_768].map(|brads| Angle { brads });
    f.world.orders.get_mut(f.hero).unwrap().turning_to = Some(Turn { heading, left_at });
    f.world.transform.get_mut(f.hero).unwrap().facing = elsewhere;
    super::support::run(&mut f.world, 1);
    assert_eq!(f.world.orders.get(f.hero).unwrap().turning_to, None);

    // Set back to where the turn left it, the body stays.
    f.world.transform.get_mut(f.hero).unwrap().facing = left_at;
    super::support::run(&mut f.world, 5);
    assert_eq!(f.world.transform.get(f.hero).unwrap().facing, left_at);
}

#[test]
fn chasing_moving_target_keeps_route_without_per_tick_replanning() {
    for attack in [true, false] {
        let mut world = World::on_map(&crate::KITS, dotaoss_core::map_of(dotaoss_core::DOTA_ID));
        world.all_vision = true;
        let chaser_start = Vec2::from_ints(3000, 6500);
        let target_start = Vec2::from_ints(8200, 8200);
        let chaser = seated_hero(&mut world, chaser_start, HeroId::AXE);
        let target = seat_hero(
            &mut world,
            1,
            if attack { Team::Dire } else { Team::Radiant },
            target_start,
        );
        world.set_order(chaser, UnitOrder::Hold);
        world.set_order(target, UnitOrder::Hold);
        super::support::run(&mut world, 6);

        // Move the target continuously across open ground while the chaser pursues from ~5400u away.
        world.set_order(
            target,
            UnitOrder::Move {
                pos: Vec2::from_ints(9100, 9100),
            },
        );
        let searches_before = world.planner.searches();
        world.set_order(
            chaser,
            if attack {
                UnitOrder::Attack {
                    target,
                    last_seen: target_start,
                }
            } else {
                UnitOrder::Follow {
                    target,
                    last_seen: target_start,
                }
            },
        );
        super::support::run(&mut world, 90);
        let searches_used = world.planner.searches() - searches_before;
        let chaser_pos = world.pos(chaser).expect("chaser alive");
        let target_pos = world.pos(target).expect("target alive");

        assert!(
            !target_pos.within(target_start, Fixed::from_int(500)),
            "control: moving target must walk across open ground ({target_start:?} -> {target_pos:?})"
        );
        assert!(
            !chaser_pos.within(chaser_start, Fixed::from_int(500)),
            "control: chaser must walk toward moving target ({chaser_start:?} -> {chaser_pos:?})"
        );
        assert!(
            (1..=2).contains(&searches_used),
            "chasing a moving target across open ground (attack={attack}) must plan once and keep its route: ran {searches_used} searches over 90 ticks"
        );
    }
}

#[test]
fn range_route_retargets_last_leg_and_falls_back_on_edge_cases() {
    use crate::game::{Clearance, Obstacles, Route, systems::walk::keeps_route};

    let mut grid = dotaoss_core::CellGrid::open();
    // Vertical wall at cx = 110 (x = 7040..7104), cy = 96..106 (y = 6144..6784).
    for cy in 96..106 {
        grid.close_cell(110, cy);
    }
    // Unwalkable cliff block east of x = 7680 (cx >= 120), cy = 90..110.
    for cy in 90..110 {
        for cx in 120..126 {
            grid.close_cell(cx, cy);
        }
    }
    let field = Clearance::from_cells(grid);
    let ob = Obstacles {
        field: &field,
        extra: &[],
        base_blockers: &[],
        team: Team::Neutral,
        fissures: &[],
        skip_fissure_of: None,
    };
    let room = Fixed::from_int(32);
    let arrive = Fixed::from_int(200);

    // 1. Empty corners (< 2, no last corner) safely falls back to replan.
    let mut empty = Route {
        goal: Some(Vec2::from_ints(6500, 6400)),
        end: Vec2::from_ints(6301, 6400),
        reach: arrive,
        corners: Vec::new(),
        done: false,
        round: Vec::new(),
    };
    assert!(!keeps_route(
        &ob,
        &mut empty,
        Vec2::from_ints(6000, 6400),
        Vec2::from_ints(6520, 6400),
        arrive,
        room,
    ));

    // 2. Single-corner route (anchor = from): swings end forward across open ground.
    let from = Vec2::from_ints(6000, 6400);
    let mut single = Route {
        goal: Some(Vec2::from_ints(6500, 6400)),
        end: Vec2::from_ints(6301, 6400),
        reach: arrive,
        corners: vec![Vec2::from_ints(6301, 6400)],
        done: true,
        round: Vec::new(),
    };
    let stepped = Vec2::from_ints(6540, 6400);
    assert!(keeps_route(&ob, &mut single, from, stepped, arrive, room));
    assert_eq!(single.goal, Some(stepped));
    assert_eq!(single.corners[0], single.end);
    assert!(single.end.within(stepped, arrive));
    assert!(!single.done);

    // 3. Multi-corner route (anchor = corners[len - 2]): falls back to replan when the target
    //    steps behind the wall at x = 7040..7104.
    let anchor = Vec2::from_ints(6800, 6400);
    let mut multi = Route {
        goal: Some(Vec2::from_ints(7200, 6400)),
        end: Vec2::from_ints(7001, 6400),
        reach: arrive,
        corners: vec![
            Vec2::from_ints(6400, 6400),
            anchor,
            Vec2::from_ints(7001, 6400),
        ],
        done: false,
        round: Vec::new(),
    };
    let behind_wall = Vec2::from_ints(7270, 6400);
    assert!(!keeps_route(
        &ob,
        &mut multi,
        Vec2::from_ints(6200, 6400),
        behind_wall,
        arrive,
        room,
    ));

    // 4. Target steps onto an unwalkable cliff at cx >= 120 (x >= 7680):
    //    - While `stop` remains on walkable ground west of x = 7680, keeps route.
    //    - Once target moves deep enough onto the cliff that `stop` enters unwalkable cells,
    //      falls back to replan.
    let cliff_anchor = Vec2::from_ints(7300, 6400);
    let mut cliff = Route {
        goal: Some(Vec2::from_ints(7800, 6400)),
        end: Vec2::from_ints(7601, 6400),
        reach: arrive,
        corners: vec![
            Vec2::from_ints(7150, 6400),
            cliff_anchor,
            Vec2::from_ints(7601, 6400),
        ],
        done: false,
        round: Vec::new(),
    };
    let shallow_cliff = Vec2::from_ints(7820, 6400);
    assert!(keeps_route(
        &ob,
        &mut cliff,
        Vec2::from_ints(7150, 6400),
        shallow_cliff,
        arrive,
        room,
    ));
    assert!(cliff.end.within(shallow_cliff, arrive));
    assert!(cliff.end.x < Fixed::from_int(7680));

    let deep_cliff = Vec2::from_ints(7920, 6400);
    assert!(!keeps_route(
        &ob,
        &mut cliff,
        Vec2::from_ints(7150, 6400),
        deep_cliff,
        arrive,
        room,
    ));
}

#[test]
fn non_player_lane_creep_does_not_use_player_close_in_step() {
    let mut world = World::new(&crate::KITS);
    let hero_pos = Vec2::from_ints(13_448, 5000);
    let _hero = seated_hero(&mut world, hero_pos, HeroId::AXE);
    let creep = world.spawn_unit(&MELEE_CREEP, Team::Radiant, Vec2::from_ints(13_248, 5000));
    world.settle();
    world.set_order(creep, UnitOrder::Move { pos: hero_pos });
    for _ in 0..45 {
        world.step();
    }
    let at = world.pos(creep).expect("creep alive");
    let gap = (dotaoss_core::isqrt64(at.distance_squared(hero_pos)) >> Fixed::FRAC_BITS) as i32;
    assert!(
        gap >= 55,
        "non-player lane creep must not use player-controlled 41u close_in_step (stopped at gap={gap}u, pos={at:?})"
    );
}
