//! The attack cycle and uphill misses.

use bota_core::{MELEE_CREEP, NeutralKind, attack_gain, facing_towards, rules};

use crate::game::{
    ActionPhase, ActionState, Entity, Ground, Health, MatchRng, UnitOrder, World, wire_id,
};
use bota_proto::{Angle, EventKind, Fixed, HeroId, Order, SlotId, Target, Team, Vec2};

use super::support::*;

#[test]
fn a_swing_waits_on_the_angle_it_is_looking_at() {
    let (mut world, attacker, mark) = duel(100);
    world.set_target(attacker, mark);
    // Turned right away from it: in reach, seen, but not looked at.
    if let Some(at) = world.transform.get_mut(attacker) {
        at.facing = Angle { brads: 32768 };
    }
    world.run_actions();
    assert_eq!(
        swinging(&world, attacker),
        None,
        "nothing begins while it is looking the other way"
    );
    // Looking straight at it.
    if let Some(at) = world.transform.get_mut(attacker) {
        at.facing = Angle { brads: 0 };
    }
    world.run_actions();
    assert!(
        swinging(&world, attacker).is_some(),
        "and begins once it is"
    );
}

#[test]
fn a_swing_waits_on_being_able_to_see_at_all() {
    let (mut world, attacker, mark) = duel(100);
    world.set_target(attacker, mark);
    if let Some(seen) = world.visibility.get_mut(mark) {
        seen.clear();
    }
    world.run_actions();
    assert_eq!(
        swinging(&world, attacker),
        None,
        "what a side has no eyes on it does not swing at"
    );
}

#[test]
fn a_swing_waits_on_reach() {
    let (mut world, attacker, mark) = duel(600);
    world.set_target(attacker, mark);
    world.run_actions();
    assert_eq!(swinging(&world, attacker), None, "too far to touch");
}

#[test]
fn a_swing_lands_on_whoever_it_began_against() {
    let (mut world, attacker, mark) = duel(100);
    let other = world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5100, 5000));
    world.settle();
    world.set_target(attacker, mark);
    world.step();
    assert!(swinging(&world, attacker).is_some(), "the swing began");
    // Set on somebody else halfway through.
    world.set_target(attacker, other);
    let was = world.health.get(mark).expect("standing").hp;
    run(&mut world, ticks_of(rules::MELEE_CREEP_ATTACK_POINT) + 1);
    assert!(
        world.health.get(mark).expect("standing").hp < was,
        "and landed on the one it began against"
    );
}

#[test]
fn a_swing_that_began_still_connects_a_little_past_reach() {
    let (mut world, attacker, mark) = duel(100);
    world.set_target(attacker, mark);
    world.step();
    assert!(
        swinging(&world, attacker).is_some(),
        "the swing began in reach"
    );
    // Backs off by less than the leeway while the swing is under way.
    let just_out = rules::MELEE_CREEP_ATTACK_RANGE + 60;
    let was = world.health.get(mark).expect("standing").hp;
    for _ in 0..ticks_of(rules::MELEE_CREEP_ATTACK_POINT) + 1 {
        if let Some(at) = world.transform.get_mut(mark) {
            at.pos = Vec2::from_ints(5000 + just_out, 5000);
        }
        world.step();
    }
    assert!(
        world.health.get(mark).expect("standing").hp < was,
        "a step past reach does not shake it off"
    );
}

#[test]
fn a_swing_is_given_up_when_the_target_gets_away() {
    let (mut world, attacker, mark) = duel(100);
    world.set_target(attacker, mark);
    world.step();
    assert!(
        swinging(&world, attacker).is_some(),
        "the swing began in reach"
    );
    let far = rules::MELEE_CREEP_ATTACK_RANGE + rules::ATTACK_RANGE_LEEWAY + 200;
    let was = world.health.get(mark).expect("standing").hp;
    if let Some(at) = world.transform.get_mut(mark) {
        at.pos = Vec2::from_ints(5000 + far, 5000);
    }
    world.step();
    assert_eq!(
        swinging(&world, attacker),
        None,
        "the swing is given up the moment it gets away"
    );
    assert_eq!(
        world.action.get(attacker).map(|a| a.attack_cooldown),
        Some(0),
        "and costs nothing, so the next one may start at once"
    );
    assert_eq!(
        world.health.get(mark).expect("standing").hp,
        was,
        "nothing was struck"
    );
}

#[test]
fn a_swing_is_given_up_when_the_target_falls() {
    let (mut world, attacker, mark) = duel(100);
    world.set_target(attacker, mark);
    world.step();
    assert!(swinging(&world, attacker).is_some());
    world.health.insert(mark, Health { hp: Fixed::ZERO });
    world.step();
    assert_eq!(
        swinging(&world, attacker),
        None,
        "there is nothing left to strike"
    );
}

#[test]
fn a_swing_is_given_up_when_the_target_is_lost_from_sight() {
    let (mut world, attacker, mark) = duel(100);
    world.set_target(attacker, mark);
    world.step();
    assert!(swinging(&world, attacker).is_some());
    // Blinded to it, the way stepping into fog would.
    if let Some(seen) = world.visibility.get_mut(mark) {
        seen.clear();
    }
    world.run_actions();
    assert_eq!(
        swinging(&world, attacker),
        None,
        "it does not finish a swing at what it can no longer see"
    );
}

#[test]
fn a_swing_costs_the_swinger_the_ground_it_stands_on() {
    let (mut world, hero, theirs, ours, _foe) = a_lane_with_a_hero(300);
    // Nothing else for it to fight, so it takes the hero and keeps after it.
    world.despawn(ours);
    world.transform.get_mut(hero).expect("hero").pos = Vec2::from_ints(5280, 5000);
    attack_click(&mut world, theirs);
    world.advance_trusted(&[]);
    assert_eq!(
        world.target_of(theirs),
        Some(hero),
        "the creep takes the one in front of it"
    );
    let before = gap_along_lane(&world, hero, theirs);
    for _ in 0..60 {
        seat_order(
            &mut world,
            Order::Move {
                target: Target::Pos(Vec2::from_ints(3000, 5000)),
            },
        );
    }
    let after = gap_along_lane(&world, hero, theirs);
    // The creep is the faster of the two: only the ticks it spends rooted in
    // its swings let the hero pull away at all.
    assert!(
        after > before + 200,
        "the hero should be pulling away: {before} then {after}"
    );
}

#[test]
fn an_order_to_break_off_gives_up_a_swing_that_has_not_landed() {
    let (mut world, hero, theirs, _ours, _foe) = a_lane_with_a_hero(150);
    attack_click(&mut world, theirs);
    for _ in 0..60 {
        if swinging(&world, hero).is_some() {
            break;
        }
        world.advance_trusted(&[]);
    }
    assert!(
        swinging(&world, hero).is_some(),
        "the hero should be mid-swing by now"
    );
    stop_click(&mut world);
    let action = world.action.get(hero).copied().expect("acting");
    assert_eq!(action.state, ActionState::Ready, "the swing is given up");
    assert_eq!(action.attack_cooldown, 0, "and nothing was spent on it");
}

#[test]
fn an_order_after_a_swing_lands_does_not_hurry_the_next_one() {
    let (mut world, hero, theirs, _ours, _foe) = a_lane_with_a_hero(150);
    attack_click(&mut world, theirs);
    for _ in 0..120 {
        if recovering(&world, hero) {
            break;
        }
        world.advance_trusted(&[]);
    }
    let before = world
        .action
        .get(hero)
        .copied()
        .expect("acting")
        .attack_cooldown;
    assert!(
        before > 0,
        "the swing that landed spent the wait for the next"
    );
    stop_click(&mut world);
    assert!(!recovering(&world, hero), "the recovery is cancelled");
    let gain = attack_gain(world.stats.get(hero).expect("settled").attack_speed);
    assert_eq!(
        world.action.get(hero).expect("acting").attack_cooldown,
        before - gain,
        "but the wait for the next swing runs on"
    );
}

#[test]
fn ranged_attacks_miss_uphill_and_say_so_but_never_on_level_ground() {
    let ground = Ground::of(crate::game::dota_terrain());
    let (source, level, uphill) = nearby_elevations(&ground);
    let level_damage =
        ranged_damage_after_ticks(source, level, &UPHILL_TEST_ATTACKER, &UPHILL_TEST_TARGET);
    let uphill_damage =
        ranged_damage_after_ticks(source, uphill, &UPHILL_TEST_ATTACKER, &UPHILL_TEST_TARGET);
    assert!(level_damage > 0, "the level-ground control must attack");
    assert!(uphill_damage < level_damage, "uphill attacks must miss");
    assert!(
        uphill_damage > level_damage / 2,
        "the uphill miss rate must stay near one quarter"
    );
    let (level_landed, level_missed) =
        ranged_swings_after_ticks(source, level, &UPHILL_TEST_ATTACKER, &UPHILL_TEST_TARGET);
    let (uphill_landed, uphill_missed) =
        ranged_swings_after_ticks(source, uphill, &UPHILL_TEST_ATTACKER, &UPHILL_TEST_TARGET);
    assert!(level_landed > 0, "the level-ground control lands");
    assert_eq!(level_missed, 0, "and nothing misses on level ground");
    assert!(uphill_missed > 0, "uphill, misses are told of");
    assert!(
        uphill_missed < uphill_landed,
        "and they are the smaller part: {uphill_missed} of {}",
        uphill_landed + uphill_missed
    );
}

#[test]
fn buildings_never_evade_uphill_but_flying_attackers_miss_too() {
    let ground = Ground::of(crate::game::dota_terrain());
    let (source, level, uphill) = nearby_elevations(&ground);
    let building_level =
        ranged_damage_after_ticks(source, level, &UPHILL_TEST_ATTACKER, &UPHILL_TEST_BUILDING);
    let building_uphill =
        ranged_damage_after_ticks(source, uphill, &UPHILL_TEST_ATTACKER, &UPHILL_TEST_BUILDING);
    let flying_level = ranged_damage_after_ticks(
        source,
        level,
        &UPHILL_TEST_FLYING_ATTACKER,
        &UPHILL_TEST_TARGET,
    );
    let flying_uphill = ranged_damage_after_ticks(
        source,
        uphill,
        &UPHILL_TEST_FLYING_ATTACKER,
        &UPHILL_TEST_TARGET,
    );
    assert_eq!(building_uphill, building_level, "buildings do not evade");
    // 7.41: "Units with free movement now can miss their attacks when
    // attacking uphill targets."
    assert!(
        flying_uphill < flying_level,
        "flying attacks miss uphill too"
    );
}

#[test]
fn ranged_heroes_miss_uphill_against_buildings_while_ranged_creeps_do_not() {
    const UPHILL_HERO_ATTACKER: bota_core::UnitDef = bota_core::UnitDef {
        kind: bota_proto::UnitKind::Hero,
        ..UPHILL_TEST_ATTACKER
    };
    const UPHILL_BARRACKS: bota_core::UnitDef = bota_core::UnitDef {
        kind: bota_proto::UnitKind::Barracks,
        ..UPHILL_TEST_BUILDING
    };
    let ground = Ground::of(crate::game::dota_terrain());
    let (source, level, uphill) = nearby_elevations(&ground);
    let hero_tower_level =
        ranged_damage_after_ticks(source, level, &UPHILL_HERO_ATTACKER, &UPHILL_TEST_BUILDING);
    let hero_tower_uphill =
        ranged_damage_after_ticks(source, uphill, &UPHILL_HERO_ATTACKER, &UPHILL_TEST_BUILDING);
    let hero_rax_level =
        ranged_damage_after_ticks(source, level, &UPHILL_HERO_ATTACKER, &UPHILL_BARRACKS);
    let hero_rax_uphill =
        ranged_damage_after_ticks(source, uphill, &UPHILL_HERO_ATTACKER, &UPHILL_BARRACKS);
    assert!(
        hero_tower_uphill < hero_tower_level && hero_tower_uphill > hero_tower_level / 2,
        "ranged heroes miss ~25% uphill vs towers: {hero_tower_uphill} vs {hero_tower_level}"
    );
    assert!(
        hero_rax_uphill < hero_rax_level && hero_rax_uphill > hero_rax_level / 2,
        "ranged heroes miss ~25% uphill vs barracks: {hero_rax_uphill} vs {hero_rax_level}"
    );
}

#[test]
fn uphill_eligibility_keeps_the_elevation_at_release() {
    let ground = Ground::of(crate::game::dota_terrain());
    let (low, _, high) = nearby_elevations(&ground);
    let low_tier = ground.tier(low);
    let high_tier = ground.tier(high);
    let moved_up = manual_projectile_damage(high, high, low_tier, false);
    let moved_down = manual_projectile_damage(low, high, high_tier, false);
    let pierced_down = manual_projectile_damage(high, high, low_tier, true);
    assert_eq!(
        moved_down, 512,
        "a shot released on level ground stays accurate as the attacker moves down"
    );
    assert!(
        moved_up < moved_down && moved_up > moved_down / 2,
        "a shot released uphill can still miss after the attacker moves up"
    );
    assert_eq!(pierced_down, 512, "a shot that pierces never misses uphill");
}

/// A race set up the same for both sides, two heroes striking a neutral
/// creep that stands as far from either: the creep turns on one of them, and
/// one blow is felt first. Neither is settled by which side was spawned into
/// the lower slots, so over matches each side takes its share of the kills.
#[test]
fn neither_side_takes_every_kill_of_an_even_race() {
    let mut kills = [0u32; 2];
    for seed in 0..40 {
        let mut world = World::new();
        world.rng = MatchRng::new(&[7; 32], seed);
        let at = Vec2::from_ints(5000, 5000);
        let mark = world.spawn_unit(&MELEE_CREEP, Team::Neutral, at);
        let sides = [
            (Team::Radiant, at - Vec2::from_ints(300, 0)),
            (Team::Dire, at + Vec2::from_ints(300, 0)),
        ]
        .map(|(team, from)| {
            let hero = world.spawn_hero(team, from, SlotId(0), HeroId::SHADOW_FIEND);
            if let Some(transform) = world.transform.get_mut(hero) {
                transform.facing = facing_towards(from, at);
            }
            hero
        });
        world.settle();
        world.health.insert(
            mark,
            Health {
                hp: Fixed::from_int(1),
            },
        );
        for hero in sides {
            world.set_order(
                hero,
                UnitOrder::Attack {
                    target: mark,
                    last_seen: at,
                },
            );
        }
        let killer = (0..90)
            .flat_map(|_| world.step())
            .find_map(|event| match event.kind() {
                EventKind::Died { unit, killer, .. } if unit == wire_id(mark) => killer,
                _ => None,
            })
            .expect("the mark falls");
        let side = sides
            .iter()
            .position(|hero| wire_id(*hero) == killer)
            .expect("one of the two struck it");
        kills[side] += 1;
    }
    assert!(
        kills.iter().all(|won| *won >= 10),
        "each side takes a fair share of the kills: {kills:?}"
    );
}

/// What one tick of an attacker's cycle shows: `B` in the windup, `A` in
/// the recovery, `.` ready; with `*` when a missile of its left this tick
/// and `!` when its target lost health.
fn cycle_marks(world: &mut World, attacker: Entity, mark: Entity, ticks: u32) -> String {
    let shots = |world: &World| {
        world
            .entities
            .iter()
            .filter(|e| {
                world
                    .projectile
                    .get(*e)
                    .is_some_and(|shot| shot.source == Some(attacker))
            })
            .count()
    };
    let mut marks = String::new();
    for _ in 0..ticks {
        let (hp, flying) = (world.health.get(mark).map(|h| h.hp), shots(world));
        world.step();
        marks.push(match world.action.get(attacker).map(|a| a.state) {
            Some(ActionState::Attack {
                phase: ActionPhase::Before { .. },
                ..
            }) => 'B',
            Some(ActionState::Attack { .. }) => 'A',
            _ => '.',
        });
        if shots(world) > flying {
            marks.push('*');
        }
        if world.health.get(mark).map(|h| h.hp) < hp {
            marks.push('!');
        }
    }
    marks
}

/// The first tick in `marks` that carries `mark`, counted from zero.
fn first_tick_with(marks: &str, mark: char) -> Option<usize> {
    let at = marks.find(mark)?;
    Some(marks[..at].matches(['B', 'A', '.']).count() - 1)
}

/// Each run of one phase in `marks`, as (what, ticks), dropping the shot and
/// hit marks into the run they fell in.
fn phase_runs(marks: &str) -> Vec<(char, usize)> {
    let mut runs: Vec<(char, usize)> = Vec::new();
    for phase in marks.chars().filter(|c| matches!(c, 'B' | 'A' | '.')) {
        match runs.last_mut() {
            Some((last, len)) if *last == phase => *len += 1,
            _ => runs.push((phase, 1)),
        }
    }
    runs
}

/// Dota's attack timings, tick for tick at 30 ticks a second: the windup of
/// the attack point, the hit or the missile at its end, the backswing, and
/// the attack time between two starts, all at the attacker's attack speed.
/// Lane creeps (100 attack speed): melee 0.467 + 0.533 every 1 s, ranged
/// 0.5 + 0.3 every 1 s, siege 0.7 + 1.3 every 3 s. Shadow Fiend at level one
/// (125 attack speed): 0.5 + 0.54 every 1.6 s, each divided by 1.25. A giant wolf
/// (likewise 125): 0.33 + 0.64 every 2 s.
#[test]
fn the_attack_cycle_keeps_dotas_timings() {
    use bota_core::{RANGED_CREEP, SIEGE_CREEP, UnitDef};
    let creep = |def: &'static UnitDef, gap: i32| {
        let mut world = World::new();
        let at = Vec2::from_ints(5000, 5000);
        let attacker = world.spawn_unit(def, Team::Radiant, at);
        let mark = world.spawn_unit(&SIEGE_CREEP, Team::Dire, at + Vec2::from_ints(gap, 0));
        world.settle();
        world.set_target(attacker, mark);
        let marks = cycle_marks(&mut world, attacker, mark, 181);
        (
            marks,
            world.stats.get(attacker).expect("settled").attack_speed,
        )
    };
    for (def, gap, windup, backswing, every, launch) in [
        (&MELEE_CREEP, 100, 15, 15, 30, '!'),
        (&RANGED_CREEP, 400, 15, 9, 30, '*'),
        (&SIEGE_CREEP, 400, 21, 39, 90, '*'),
        (NeutralKind::GiantWolf.def(), 100, 8, 16, 48, '!'),
    ] {
        let (marks, speed) = creep(def, gap);
        assert_eq!(speed, Fixed::from_int(def.attack_speed));
        let runs = phase_runs(&marks);
        assert_eq!(runs[0], ('B', windup), "{:?} windup: {marks}", def.kind);
        assert_eq!(
            runs[1],
            ('A', backswing),
            "{:?} backswing: {marks}",
            def.kind
        );
        assert_eq!(
            first_tick_with(&marks, launch),
            Some(windup),
            "{:?} lets go at the point, the windup's ticks after it began: {marks}",
            def.kind
        );
        let starts: Vec<usize> = phase_runs(&marks)
            .iter()
            .scan(0, |at, (phase, len)| {
                let start = *at;
                *at += len;
                Some((*phase == 'B').then_some(start))
            })
            .flatten()
            .collect();
        assert!(
            starts.windows(2).all(|pair| pair[1] - pair[0] == every),
            "{:?} attacks every {every} ticks: {marks}",
            def.kind
        );
    }
    // Shadow Fiend, ordered to deny a creep of his own in reach that he
    // faces: nothing else draws him, so the order alone starts the swing.
    let mut world = World::new();
    let fiend = seated_hero(
        &mut world,
        Vec2::from_ints(5000, 5000),
        HeroId::SHADOW_FIEND,
    );
    let mark = world.spawn_unit(&MELEE_CREEP, Team::Radiant, Vec2::from_ints(5400, 5000));
    world.settle();
    world.health.insert(
        mark,
        Health {
            hp: Fixed::from_int(250),
        },
    );
    let mark_at = world.pos(mark).expect("the mark stands");
    super::hero_harness::face_toward(&mut world, fiend, mark_at);
    world.step();
    assert_eq!(swinging(&world, fiend), None, "idle until ordered");
    attack_click(&mut world, mark);
    assert!(
        swinging(&world, fiend).is_some(),
        "the windup begins on the order's tick"
    );
    assert_eq!(
        world.stats.get(fiend).expect("settled").attack_speed,
        Fixed::from_int(125)
    );
    let marks = cycle_marks(&mut world, fiend, mark, 120);
    let runs = phase_runs(&marks);
    assert_eq!(runs[0], ('B', 11), "the rest of a 12-tick windup: {marks}");
    assert_eq!(
        first_tick_with(&marks, '*').map(|tick| tick + 1),
        Some(12),
        "the missile leaves 12 ticks after the order: {marks}"
    );
    assert_eq!(runs[1], ('A', 13), "a 13-tick backswing: {marks}");
    let cycle: Vec<usize> = runs.iter().map(|(_, len)| *len).collect();
    // Windup + backswing + idle per swing: 1.28 s is 38.4 ticks, so the
    // starts come 38 or 39 ticks apart.
    let periods: Vec<usize> = cycle[1..].chunks(3).map(|c| c.iter().sum()).collect();
    assert!(
        periods.iter().take(2).all(|p| *p == 38 || *p == 39),
        "Shadow Fiend swings every 1.28 s: {marks}"
    );
}

/// Pudge swings by hand at Liquipedia's 0.5 + 1.17: the windup and the
/// backswing, tick for tick at his attack speed, and the strike between them.
#[test]
fn pudge_recovers_from_a_swing_for_1_17_seconds() {
    let mut world = World::new();
    let pudge = seated_hero(&mut world, Vec2::from_ints(5000, 5000), HeroId::PUDGE);
    let mark = world.spawn_unit(&MELEE_CREEP, Team::Radiant, Vec2::from_ints(5150, 5000));
    world.settle();
    world.health.insert(
        mark,
        Health {
            hp: Fixed::from_int(250),
        },
    );
    let mark_at = world.pos(mark).expect("the mark stands");
    super::hero_harness::face_toward(&mut world, pudge, mark_at);
    world.step();
    attack_click(&mut world, mark);
    assert_eq!(
        world.stats.get(pudge).expect("settled").attack_speed,
        Fixed::from_int(113)
    );
    let marks = cycle_marks(&mut world, pudge, mark, 120);
    let runs = phase_runs(&marks);
    // At 113 attack speed: 0.5 s is a 13-tick windup before the blow, 1.17 s
    // a backswing of 31 ticks from it (it was 400 ms, 11 ticks).
    assert_eq!(runs[0], ('B', 13), "the windup: {marks}");
    assert_eq!(runs[1], ('A', 31), "the backswing: {marks}");
}

mod siege_tower_integer_loss {
    //! Dota 7.42a (build 6997) measurement: stock Tier-1 (12 armor) and Tier-2 (16 armor) tower matrix.
    use crate::game::{Hit, HitEffect, Place, UnitOrder, World};
    use bota_core::{SIEGE_CREEP, TOWERS, UnitDef, rules};
    use bota_proto::{DamageKind, Fixed, Team, Vec2};

    const fn fixed_siege_roll(damage: i32) -> UnitDef {
        UnitDef {
            damage,
            damage_spread: 0,
            ..SIEGE_CREEP
        }
    }

    static STOCK_ROLLS: [UnitDef; 12] = [
        fixed_siege_roll(35),
        fixed_siege_roll(36),
        fixed_siege_roll(37),
        fixed_siege_roll(38),
        fixed_siege_roll(39),
        fixed_siege_roll(40),
        fixed_siege_roll(41),
        fixed_siege_roll(42),
        fixed_siege_roll(43),
        fixed_siege_roll(44),
        fixed_siege_roll(45),
        fixed_siege_roll(46),
    ];

    fn tower_hp_loss(def: &'static UnitDef) -> i32 {
        let mut world = World::new();
        let at = Vec2::from_ints(5000, 5000);
        let tower = world.spawn_building(
            &TOWERS[0],
            Team::Dire,
            at + Vec2::from_ints(120, 0),
            Place::Tower { lane: 0, tier: 1 },
        );
        let creep = world.spawn_creep(def, Team::Radiant, at, 0, 0);
        world.settle();
        assert_eq!(world.stats.get(tower).unwrap().armor, Fixed::from_int(12));
        assert_eq!(world.stats.get(creep).unwrap().damage, def.damage);
        assert!(world.can_see(Team::Radiant, tower));
        world.set_target(creep, tower);
        world.set_order(
            creep,
            UnitOrder::Attack {
                target: tower,
                last_seen: world.transform.get(tower).unwrap().pos,
            },
        );
        let full = world.health.get(tower).unwrap().hp;
        for _ in 0..90 {
            world.step();
            let hp = world.health.get(tower).unwrap().hp;
            if hp < full {
                return (full - hp).to_int();
            }
        }
        panic!("the creep never hit the fixture tower");
    }

    #[test]
    fn stock_siege_rolls_use_one_final_ceiling_against_tier_one() {
        assert_eq!(
            (
                SIEGE_CREEP.damage,
                SIEGE_CREEP.damage + SIEGE_CREEP.damage_spread
            ),
            (35, 46)
        );
        let losses = std::array::from_fn::<_, 12, _>(|index| tower_hp_loss(&STOCK_ROLLS[index]));
        assert_eq!(losses, [51, 53, 54, 56, 57, 59, 60, 62, 63, 64, 66, 67]);
    }
    #[test]
    fn melee_flagbearer_and_ranged_creeps_keep_fractional_class_damage_until_armor() {
        const MELEE: UnitDef = UnitDef {
            damage: 25,
            damage_spread: 0,
            ..bota_core::MELEE_CREEP
        };
        const FLAGBEARER: UnitDef = UnitDef {
            damage: 25,
            damage_spread: 0,
            ..bota_core::FLAGBEARER_CREEP
        };
        const RANGED: UnitDef = UnitDef {
            damage: 25,
            damage_spread: 0,
            ..bota_core::RANGED_CREEP
        };
        assert_eq!(
            [
                tower_hp_loss(&MELEE),
                tower_hp_loss(&FLAGBEARER),
                tower_hp_loss(&RANGED)
            ],
            [11, 11, 6]
        );
    }

    #[test]
    fn tier_two_sixteen_armor_backdoor_and_open_siege_rolls() {
        let rolls = [35, 36, 40, 46];
        let open_losses = rolls.map(|roll| {
            let mut world = World::new();
            let at = Vec2::from_ints(5000, 5000);
            let tower = world.spawn_building(
                &TOWERS[1],
                Team::Dire,
                at + Vec2::from_ints(120, 0),
                Place::Tower { lane: 0, tier: 2 },
            );
            let def = match roll {
                35 => &STOCK_ROLLS[0],
                36 => &STOCK_ROLLS[1],
                40 => &STOCK_ROLLS[5],
                46 => &STOCK_ROLLS[11],
                _ => unreachable!(),
            };
            let creep = world.spawn_creep(def, Team::Radiant, at, 0, 0);
            world.settle();
            assert_eq!(world.stats.get(tower).unwrap().armor, Fixed::from_int(16));
            world.set_target(creep, tower);
            world.set_order(
                creep,
                UnitOrder::Attack {
                    target: tower,
                    last_seen: world.transform.get(tower).unwrap().pos,
                },
            );
            let full = world.health.get(tower).unwrap().hp;
            for _ in 0..90 {
                world.step();
                let hp = world.health.get(tower).unwrap().hp;
                if hp < full {
                    assert!(
                        !world.backdoor_on(tower),
                        "nearby lane creep must clear Tier-2 Backdoor"
                    );
                    return (full - hp).to_int();
                }
            }
            panic!("the siege creep never hit Tier-2 tower");
        });
        assert_eq!(open_losses, [45, 46, 52, 59]);

        let backdoor_losses = rolls.map(|roll| {
            let mut world = World::new();
            let at = Vec2::from_ints(5000, 5000);
            let tower = world.spawn_building(
                &TOWERS[1],
                Team::Dire,
                at + Vec2::from_ints(120, 0),
                Place::Tower { lane: 0, tier: 2 },
            );
            let siege = world.spawn_creep(
                &SIEGE_CREEP,
                Team::Radiant,
                Vec2::from_ints(12000, 12000),
                0,
                0,
            );
            world.settle();
            world.step();
            assert!(
                world.backdoor_on(tower),
                "Tier-2 tower without nearby enemy lane creeps must hold Backdoor"
            );
            let full = world.health.get(tower).unwrap().hp;
            world.hits.push_back(Hit {
                proc: None,
                blockable_source_team: None,
                inflictor: None,
                source: Some(siege),
                target: tower,
                amount: roll,
                kind: DamageKind::Physical,
                damage_amp_bp: rules::NOMINAL_BP,
                attack: true,
                spell: false,
                striker: Some(bota_core::Striker::Other),
                pierces: false,
                pierces_immunity: false,
                uphill: false,
                effect: HitEffect::CreepBuildingAttack { class_pct: 250 },
                laid: crate::game::Laid::NONE,
                removal: false,
                spares: false,
                reflected: false,
                riders: crate::game::Riders::NONE,
                category: crate::game::Category::Plain,
                no_lifesteal: false,
                chaos_strike: false,
                vendetta: None,
                tidebringer: None,
                proc_item: None,
            });
            world.step();
            let loss = (full - world.health.get(tower).unwrap().hp).to_int();
            for _ in 0..21 {
                world.step();
            }
            assert_eq!(
                world.health.get(tower).unwrap().hp,
                full,
                "Backdoor-protected Tier-2 tower must mend roll {roll} loss within 0.7s"
            );
            loss
        });
        assert_eq!(backdoor_losses, [23, 23, 26, 30]);
    }
}

mod uphill_release_vs_impact_elevation {
    //! Dota 7.42a (build 6997) measurement:
    //! ranged uphill accuracy compares shooter elevation at release against target elevation at impact.
    use crate::game::{Entity, MatchRng, Modifier, UnitOrder, World, wire_id};
    use bota_core::{ModifierKind, map_of};
    use bota_proto::{EventKind, HeroId, MapId, SlotId, Team, Vec2};

    const LOW: Vec2 = Vec2::from_ints(7906, 10338);
    const HIGH: Vec2 = Vec2::from_ints(8192, 10880);
    const TARGET: Vec2 = Vec2::from_ints(8192, 10624);
    const LOW_TARGET: Vec2 = Vec2::from_ints(8192, 10176);

    fn disarm(world: &mut World, entity: Entity) {
        world.put_modifier(
            entity,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(90)),
        );
    }

    fn hit_after_moving(
        seed: u8,
        from: Vec2,
        release_target: Vec2,
        impact_source: Vec2,
        impact_target: Vec2,
    ) -> bool {
        let mut world = World::on_map(map_of(MapId(0)));
        world.all_vision = true;
        world.creeps_halted = true;
        world.rng = MatchRng::new(&[seed; 32], 0);
        assert!(world.ground.tier(LOW) < world.ground.tier(TARGET));
        assert_eq!(world.ground.tier(HIGH), world.ground.tier(TARGET));
        assert_eq!(world.ground.tier(LOW), world.ground.tier(LOW_TARGET));
        let shooter = world.spawn_hero(Team::Radiant, from, SlotId(0), HeroId::LINA);
        let target = world.spawn_hero(Team::Dire, release_target, SlotId(1), HeroId::SVEN);
        world.transform.get_mut(shooter).unwrap().pos = from;
        world.transform.get_mut(target).unwrap().pos = release_target;
        disarm(&mut world, target);
        world.settle();

        world.set_target(shooter, target);
        world.set_order(
            shooter,
            UnitOrder::Attack {
                target,
                last_seen: release_target,
            },
        );
        let in_flight = |world: &World| {
            world.entities.iter().any(|e| {
                world
                    .projectile
                    .get(e)
                    .is_some_and(|shot| shot.source == Some(shooter) && shot.target == target)
            })
        };
        for _ in 0..90 {
            world.step();
            if in_flight(&world) {
                break;
            }
        }
        assert!(
            in_flight(&world),
            "fixture needs a native ranged attack projectile"
        );
        assert_eq!(world.transform.get(shooter).unwrap().pos, from);
        world.transform.get_mut(shooter).unwrap().pos = impact_source;
        world.transform.get_mut(target).unwrap().pos = impact_target;
        disarm(&mut world, shooter);
        for _ in 0..45 {
            for event in world.step() {
                match event.kind() {
                    EventKind::Damaged {
                        source,
                        target: victim,
                        amount,
                        ..
                    } if source == Some(wire_id(shooter))
                        && victim == wire_id(target)
                        && amount > 0 =>
                    {
                        return true;
                    }
                    EventKind::Missed {
                        source,
                        target: victim,
                    } if source == Some(wire_id(shooter)) && victim == wire_id(target) => {
                        return false;
                    }
                    _ => (),
                }
            }
        }
        panic!("the ordinary projectile did not reach the target");
    }

    fn count_misses(
        n: u8,
        from: Vec2,
        release_target: Vec2,
        impact_source: Vec2,
        impact_target: Vec2,
    ) -> usize {
        (0..n)
            .filter(|&seed| {
                !hit_after_moving(seed, from, release_target, impact_source, impact_target)
            })
            .count()
    }

    #[test]
    fn stationary_uphill_misses_and_level_hits() {
        assert_eq!(count_misses(32, LOW, LOW_TARGET, LOW, LOW_TARGET), 0);
        let misses = count_misses(64, LOW, TARGET, LOW, TARGET);
        assert!(
            misses > 0 && misses < 32,
            "stationary uphill misses ~25%: {misses}/64"
        );
    }

    #[test]
    fn shooter_motion_keeps_release_elevation() {
        // Shooter rising after an uphill release still misses ~25%.
        let rising_misses = count_misses(64, LOW, TARGET, HIGH, TARGET);
        assert!(
            rising_misses > 0 && rising_misses < 32,
            "shooter rising after uphill release still misses ~25%: {rising_misses}/64"
        );
        // Shooter falling from a level high-ground release hits 100%.
        assert_eq!(
            count_misses(64, HIGH, TARGET, LOW, TARGET),
            0,
            "shooter falling from level release hits 100%"
        );
    }

    #[test]
    fn target_motion_uses_impact_elevation() {
        // Target rising onto high ground before impact misses ~25%.
        let rising_misses = count_misses(64, LOW, LOW_TARGET, LOW, TARGET);
        assert!(
            rising_misses > 0 && rising_misses < 32,
            "target rising before impact misses ~25%: {rising_misses}/64"
        );
        // Target falling to low ground after an uphill release hits 100%.
        assert_eq!(
            count_misses(64, LOW, TARGET, LOW, LOW_TARGET),
            0,
            "target falling after uphill release hits 100%"
        );
    }

    #[test]
    fn reversed_geometries_hit_when_release_equals_impact_elevation() {
        // Uphill at release -> downhill at impact (source LOW->HIGH, target TARGET->LOW_TARGET).
        assert_eq!(
            count_misses(64, LOW, TARGET, HIGH, LOW_TARGET),
            0,
            "both reverse uphill-to-downhill hits 100%"
        );
        // Downhill at release -> uphill at impact (source HIGH->LOW, target LOW_TARGET->TARGET).
        assert_eq!(
            count_misses(64, HIGH, LOW_TARGET, LOW, TARGET),
            0,
            "both reverse downhill-to-uphill hits 100%"
        );
    }
}
