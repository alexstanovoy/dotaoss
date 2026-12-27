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
    let overlap = bodies[1];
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
            assert_ne!(warm.pos(overlap), start, "the overlap must push the creep");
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
