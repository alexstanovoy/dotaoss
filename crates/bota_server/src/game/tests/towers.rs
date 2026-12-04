//! Towers at Dota 7.41f: what they are made of, how fast they shoot, what
//! their fall pays and how often they let go.

use bota_core::{
    BARRACKS_MELEE, BARRACKS_RANGED, MELEE_CREEP, RANGED_CREEP, UnitDef, rules, tower_def,
};

use crate::game::World;
use bota_proto::{Fixed, Order, Target, Team, UnitKind, Vec2};

use super::support::*;

/// A creep that bears no armor and never falls.
const TARGET: UnitDef = UnitDef {
    max_hp: 30_000,
    damage: 0,
    armor: 0,
    hp_regen: Fixed::ZERO,
    move_speed: 0,
    ..MELEE_CREEP
};

#[test]
fn every_tier_stands_and_shoots_as_in_seven_forty_one() {
    // Liquipedia, Tower (Tier 1) to (Tier 4): health, armor and damage
    // range; every tier shoots at attack speed 110 on a 0.9 s base, so a
    // shot every 0.818 s, 36 or 37 of them in 30 seconds.
    let tiers = [
        (1, 1800, 12, (88, 92)),
        (2, 2500, 16, (170, 174)),
        (3, 2500, 16, (170, 174)),
        (4, 2600, 21, (170, 174)),
    ];
    for (tier, hp, armor, (low, high)) in tiers {
        let mut world = World::new();
        let tower = world.spawn_unit(tower_def(tier), Team::Radiant, Vec2::from_ints(1500, 1500));
        let on = world.spawn_unit(&TARGET, Team::Dire, Vec2::from_ints(1900, 1500));
        world.settle();
        world.fill_pools(on);
        let stats = world.stats.get(tower).expect("settled");
        assert_eq!(world.kind.get(tower), Some(&UnitKind::Tower));
        assert_eq!(
            (stats.max_hp, stats.armor, stats.attack_speed),
            (
                Fixed::from_int(hp),
                Fixed::from_int(armor),
                Fixed::from_int(110)
            ),
            "tier {tier}"
        );
        world.set_target(tower, on);
        let mut shots = Vec::new();
        let mut shot_ticks = Vec::new();
        let mut before = world.health.get(on).expect("standing").hp;
        let mut first = None;
        while first.is_none_or(|at| world.tick < at + 900) {
            world.step();
            let now = world.health.get(on).expect("standing").hp;
            if now < before {
                first.get_or_insert(world.tick);
                shots.push((before - now).to_int());
                shot_ticks.push(world.tick);
            }
            before = now;
            assert!(world.tick < 2_000, "tier {tier}: the tower shoots");
        }
        // The shot landing on the first tick counted opens the window.
        let in_window = shots.len() - 1;
        // 0.9 BAT / 110 AS: a shot every 270 / 11 ticks, each on the tick before or after its
        // exact time, never drifting.
        for (k, at) in shot_ticks.iter().enumerate() {
            let since = (at - shot_ticks[0]) as usize;
            let exact = k * 270;
            assert!(
                since * 11 <= exact + 10 && exact <= since * 11 + 10,
                "tier {tier}: shot {k} {since} ticks after the first, exactly {k} * 270 / 11"
            );
        }
        assert!(
            (36..=37).contains(&in_window),
            "tier {tier}: {in_window} shots in 30 seconds"
        );
        assert!(
            shots.iter().all(|shot| (low..=high).contains(shot)),
            "tier {tier}: {shots:?}"
        );
        assert!(
            shots.contains(&low) && shots.contains(&high),
            "tier {tier}: {shots:?}"
        );
    }
}

#[test]
fn a_fallen_tower_pays_its_side_and_its_striker_and_a_deny_pays_both_sides_half() {
    // Dota 7.42, Tier 1: a fixed last hit of 100 ("Buildings no longer have variable last hit
    // bounties") on top of a 75 team bounty to every hero of the side; a deny pays half of it,
    // 37, to every seat of both sides (Dota 7.42a (build 6997) measurement).
    let range = rules::TOWER_TIER_BOUNTY[0];
    let team = rules::TOWER_TIER_TEAM_BOUNTY[0];
    let (mut world, _) = a_tower_and_three_seats();
    let striker = world.seats[0].unit.expect("seated");
    let mut seen = Vec::new();
    for _ in 0..40 {
        let before: Vec<i32> = world.seats.iter().map(|seat| seat.gold).collect();
        let tower = world.spawn_unit(tower_def(1), Team::Dire, Vec2::from_ints(5000, 5000));
        world.settle();
        world.health.insert(tower, health(0));
        let mut events = Vec::new();
        world.bury(vec![(tower, Some(striker))], &mut events);
        let gold: Vec<i32> = world
            .seats
            .iter()
            .zip(&before)
            .map(|(seat, was)| seat.gold - was)
            .collect();
        let last_hit = gold[0] - team;
        assert_eq!((range.min, range.max), (100, 100));
        assert_eq!(last_hit, 100, "{gold:?}");
        assert_eq!(paid(&events), Some(gold[0]), "the event tells both");
        assert_eq!(gold[1], team, "an ally anywhere gets the team bounty");
        assert_eq!(gold[2], 0, "the side that lost it gets nothing");
        seen.push(last_hit);
    }
    assert!(seen.iter().all(|&g| g == seen[0]), "the last hit is fixed");
    let (mut world, tower) = a_tower_and_three_seats();
    world.health.insert(tower, health(0));
    let denier = world.seats[2].unit.expect("seated");
    let mut events = Vec::new();
    world.bury(vec![(tower, Some(denier))], &mut events);
    let gold: Vec<i32> = world.seats.iter().map(|seat| seat.gold).collect();
    assert_eq!(gold, vec![team / 2; 3], "a deny pays every seat half");
    assert_eq!(paid(&events), Some(team / 2));
}

#[test]
fn dire_t1_deny_pays_37_gold_to_each_seat_on_both_teams() {
    let mut world = World::new();
    let tower = world.spawn_unit(tower_def(1), Team::Dire, Vec2::from_ints(5000, 5000));
    for i in 0..5u8 {
        seat_hero(
            &mut world,
            i,
            Team::Radiant,
            Vec2::from_ints(5300 + i32::from(i) * 100, 5000),
        );
        seat_hero(
            &mut world,
            5 + i,
            Team::Dire,
            Vec2::from_ints(4700 - i32::from(i) * 100, 5000),
        );
    }
    world.settle();
    world.health.insert(tower, health(0));
    let denier = world.seats[5].unit.expect("seated Dire denier");
    let mut events = Vec::new();
    world.bury(vec![(tower, Some(denier))], &mut events);
    let gold: Vec<i32> = world.seats.iter().map(|seat| seat.gold).collect();
    assert_eq!(gold, vec![37; 10]);
    assert_eq!(
        gold[..5].iter().sum::<i32>(),
        185,
        "Radiant side receives 185"
    );
    assert_eq!(gold[5..].iter().sum::<i32>(), 185, "Dire side receives 185");
    assert_eq!(paid(&events), Some(37));
}

/// A Dire tier-one tower, two Radiant seats (the first beside it, the
/// second across the map) and the Dire seat that owns it, all with no gold.
fn a_tower_and_three_seats() -> (World, crate::game::Entity) {
    a_building_and_three_seats(tower_def(1))
}

/// Dota 7.42: "Barracks last hit gold rescaled from 90-135 to 100", "Melee barracks gold per
/// player decreased from 155 to 125", "Ranged barracks gold per player increased from 90 to
/// 100": a barracks struck down pays every seat of the side that brought it down its share and
/// the striker 100 more.
#[test]
fn a_fallen_barracks_pays_its_side_its_share_and_its_striker_a_hundred() {
    for (def, team) in [(&BARRACKS_MELEE, 125), (&BARRACKS_RANGED, 100)] {
        assert_eq!(def.bounty_team, team);
        let (mut world, barracks) = a_building_and_three_seats(def);
        let striker = world.seats[0].unit.expect("seated");
        let mut events = Vec::new();
        world.bury(vec![(barracks, Some(striker))], &mut events);
        let gold: Vec<i32> = world.seats.iter().map(|seat| seat.gold).collect();
        assert_eq!(
            gold,
            vec![team + 100, team, 0],
            "struck down, {team} a seat"
        );
        assert_eq!(paid(&events), Some(team + 100));
    }
}

/// A Dire building of `def`, two Radiant seats (the first beside it, the second across the map)
/// and the Dire seat that owns it, all with no gold.
fn a_building_and_three_seats(def: &'static UnitDef) -> (World, crate::game::Entity) {
    let mut world = World::new();
    let tower = world.spawn_unit(def, Team::Dire, Vec2::from_ints(5000, 5000));
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(5300, 5000));
    seat_hero(
        &mut world,
        1,
        Team::Radiant,
        Vec2::from_ints(15_000, 15_000),
    );
    seat_hero(&mut world, 2, Team::Dire, Vec2::from_ints(4700, 5000));
    world.settle();
    world.health.insert(tower, health(0));
    (world, tower)
}

#[test]
fn a_tower_lets_go_of_a_hero_at_most_once_every_two_and_a_half_seconds() {
    // Liquipedia, Buildings, "Manual de-aggro": an attack order at an
    // allied unit makes the tower choose again, "only once every 2.5
    // seconds this way".
    let mut world = World::new();
    let tower = world.spawn_unit(tower_def(1), Team::Dire, Vec2::from_ints(5000, 5000));
    let own = world.spawn_unit(&TARGET, Team::Radiant, Vec2::from_ints(5300, 5000));
    let hero = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(5500, 5000));
    world.settle();
    let shot_at_then_shed = |world: &mut World| {
        world.set_target(tower, hero);
        attack_click(world, own);
        stop_click(world);
        world.target_of(tower)
    };
    assert_eq!(
        shot_at_then_shed(&mut world),
        Some(own),
        "the first click sheds it"
    );
    assert_eq!(
        shot_at_then_shed(&mut world),
        Some(hero),
        "a second click inside 2.5 s does not"
    );
    run(&mut world, rules::TOWER_RELEASE_COOLDOWN_TICKS);
    assert_eq!(
        shot_at_then_shed(&mut world),
        Some(own),
        "once the wait has run out, a click sheds it again"
    );
}

/// Shots a tier-one tower needs to bring a fresh lane creep down.
fn shots_to_kill(def: &'static UnitDef, upgrades: u32) -> (i32, i32, u32) {
    let mut world = World::new();
    let tower = world.spawn_unit(tower_def(1), Team::Radiant, Vec2::from_ints(1500, 1500));
    // Out of the tower's own protection, which reaches only heroes anyway.
    let on = world.spawn_unit(def, Team::Dire, Vec2::from_ints(1900, 1500));
    world.set_upgrades(on, def, upgrades);
    world.settle();
    world.fill_pools(on);
    let stats = world.stats.get(on).expect("settled");
    let (hp, armor) = (stats.max_hp.to_int(), stats.armor.to_int());
    world.set_target(tower, on);
    let mut shots = 0;
    let mut before = world.health.get(on).expect("standing").hp;
    while world.alive(on) {
        world.step();
        assert!(world.tick < 3_000, "the tower shoots");
        let now = world.health.get(on).map_or(Fixed::ZERO, |health| health.hp);
        if now < before {
            shots += 1;
        }
        before = now;
    }
    (hp, armor, shots)
}

#[test]
fn a_tier_one_tower_needs_seven_or_eight_shots_for_a_melee_creep_and_four_for_a_ranged_one() {
    // npc_units.txt, 7.41f: the tower shoots 88 to 92 and is Reinforced,
    // which deals plain damage to anything but Reinforced; Liquipedia's
    // Lane Creeps: 550 health and armor 2 (melee), 300 and 0 (ranged), +12
    // health at 7:30 and no armor growth. Armor takes
    // 0.06 a / (1 + 0.06 a) off a shot. Never three: 270 is not 550.
    for (def, upgrades, hp, armor) in [
        (&MELEE_CREEP, 0, 550, 2),
        (&MELEE_CREEP, 1, 562, 2),
        (&RANGED_CREEP, 0, 300, 0),
        (&RANGED_CREEP, 1, 312, 0),
    ] {
        // The least a shot takes is 88 and the most 92, floored after armor;
        // the creep mends about three health in the seconds it takes.
        let through = |roll: i32| roll * 100 / (100 + 6 * armor);
        let least = (hp as u32).div_ceil(through(92) as u32);
        let most = (hp as u32 + 4).div_ceil(through(88) as u32);
        let (seen_hp, seen_armor, shots) = shots_to_kill(def, upgrades);
        assert_eq!((seen_hp, seen_armor), (hp, armor), "{:?}", def.kind);
        assert!(
            (least..=most).contains(&shots),
            "{:?} after {upgrades} upgrades fell to {shots} shots, Dota says {least} to {most}",
            def.kind
        );
    }
}

#[test]
fn a_tower_drops_a_hero_that_walks_out_of_its_reach() {
    // A tower does not move, so a target past its attack range is no target:
    // it chooses again, and with nobody else about it is set on nobody.
    let mut world = World::new();
    let tower = world.spawn_unit(tower_def(1), Team::Dire, Vec2::from_ints(5000, 5000));
    let hero = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(5300, 5000));
    // A Dire lookout further down the hero's way: the tower's side keeps the
    // hero in sight after it is out of reach, as Dota's vision would.
    world.spawn_unit(&TARGET, Team::Dire, Vec2::from_ints(6400, 5000));
    world.settle();
    run(&mut world, 2);
    assert_eq!(world.target_of(tower), Some(hero), "it is set on the hero");
    seat_order(
        &mut world,
        Order::Move {
            target: Target::Pos(Vec2::from_ints(9000, 5000)),
        },
    );
    let reach = world.stats.get(tower).expect("settled").attack_range;
    let mut ticks = 0;
    while world.within_reach(tower, hero, reach) {
        assert!(ticks < 600, "the hero walks out of reach");
        world.step();
        ticks += 1;
    }
    world.step();
    assert!(world.can_see_of(tower, hero), "the hero is still in sight");
    assert_eq!(
        world.target_of(tower),
        None,
        "the tower lets go the tick after the hero is out of reach"
    );
}

#[test]
fn tower_aggro_priority_follows_live_742_tiers() {
    use crate::game::UnitOrder;
    use bota_core::{COURIER, SIEGE_CREEP};
    let mut world = World::new();
    let origin = Vec2::from_ints(5000, 5000);
    let tower = world.spawn_unit(tower_def(1), Team::Radiant, origin);
    let ally_hero = seat_hero(
        &mut world,
        0,
        Team::Radiant,
        origin + Vec2::from_ints(200, 0),
    );
    let ally_creep = world.spawn_unit(&TARGET, Team::Radiant, origin + Vec2::from_ints(0, 200));

    // Place higher-priority units FARTHER than lower-priority units so distance cannot confound.
    let p1_atk_hero = world.spawn_unit(&MELEE_CREEP, Team::Dire, origin + Vec2::from_ints(450, 0));
    let p2_atk_tower = world.spawn_unit(&MELEE_CREEP, Team::Dire, origin + Vec2::from_ints(400, 0));
    let p3_atk_ally = world.spawn_unit(&MELEE_CREEP, Team::Dire, origin + Vec2::from_ints(350, 0));
    let p4_idle_creep = world.spawn_unit(&TARGET, Team::Dire, origin + Vec2::from_ints(300, 0));
    let p5_siege = world.spawn_unit(&SIEGE_CREEP, Team::Dire, origin + Vec2::from_ints(250, 0));
    let p6_courier = world.spawn_unit(&COURIER, Team::Dire, origin + Vec2::from_ints(200, 0));
    world.settle();

    world.set_order(
        p1_atk_hero,
        UnitOrder::Attack {
            target: ally_hero,
            last_seen: origin,
        },
    );
    world.set_order(
        p2_atk_tower,
        UnitOrder::Attack {
            target: tower,
            last_seen: origin,
        },
    );
    world.set_order(
        p3_atk_ally,
        UnitOrder::Attack {
            target: ally_creep,
            last_seen: origin,
        },
    );

    let reach = world.stats.get(tower).expect("settled").acquisition;
    for expected in [
        p1_atk_hero,
        p2_atk_tower,
        p3_atk_ally,
        p4_idle_creep,
        p5_siege,
        p6_courier,
    ] {
        assert_eq!(
            world.best_valid_in_range(tower, reach, &world.candidates()),
            Some(expected)
        );
        world.despawn(expected);
    }
}

#[test]
fn tower_hero_aggro_triggers_at_500u_not_full_attack_reach() {
    let mut world = World::new();
    let origin = Vec2::from_ints(5000, 5000);
    let tower = world.spawn_unit(tower_def(1), Team::Dire, origin);
    let creep = world.spawn_unit(&TARGET, Team::Radiant, origin + Vec2::from_ints(300, 0));
    // Enemy hero at 650u: inside tower attack reach (868u) but outside 500u hero-aggro trigger.
    let hero = seat_hero(
        &mut world,
        0,
        Team::Radiant,
        origin + Vec2::from_ints(650, 0),
    );
    // Allied hero (Dire) far from tower (1000u) to also verify 500u is tower-to-attacker.
    let victim = seat_hero(&mut world, 1, Team::Dire, origin + Vec2::from_ints(1000, 0));
    world.settle();
    world.set_target(tower, creep);

    world.rouse_bystanders(hero, victim);
    assert_eq!(
        world.target_of(tower),
        Some(creep),
        "attack order at 650u (> 500u) does not pull tower aggro"
    );

    // Move attacker within 500u (450u); victim stays 1000u away from tower.
    world.transform.get_mut(hero).expect("hero").pos = origin + Vec2::from_ints(450, 0);
    world.rouse_bystanders(hero, victim);
    assert_eq!(
        world.target_of(tower),
        Some(hero),
        "attack order at 450u (<= 500u) pulls tower aggro even when victim > 500u away"
    );
}

#[test]
fn tower_ally_click_deaggro_demotes_hero_even_when_closer_or_only_siege_in_range() {
    use bota_core::SIEGE_CREEP;
    let mut world = World::new();
    let origin = Vec2::from_ints(5000, 5000);
    let tower = world.spawn_unit(tower_def(1), Team::Dire, origin);
    // Hero is CLOSER to tower (300u) than the only other valid target (a Siege creep at 600u).
    let hero = seat_hero(
        &mut world,
        0,
        Team::Radiant,
        origin + Vec2::from_ints(300, 0),
    );
    let siege = world.spawn_unit(
        &SIEGE_CREEP,
        Team::Radiant,
        origin + Vec2::from_ints(600, 0),
    );
    world.settle();
    world.set_target(tower, hero);

    // Hero A-clicks full-HP (non-deniable) allied Siege creep, then immediately cancels with Stop.
    attack_click(&mut world, siege);
    stop_click(&mut world);
    assert_eq!(
        world.target_of(tower),
        Some(siege),
        "de-aggro demotes hero behind farther Siege creep and tower holds the new target"
    );

    // Also verify Call::Off still works at 650u (outside 500u aggro radius, inside 868u reach).
    run(&mut world, rules::TOWER_RELEASE_COOLDOWN_TICKS);
    world.transform.get_mut(hero).expect("hero").pos = origin + Vec2::from_ints(650, 0);
    world.set_target(tower, hero);
    attack_click(&mut world, siege);
    stop_click(&mut world);
    assert_eq!(
        world.target_of(tower),
        Some(siege),
        "ally-click de-aggro remains active across full tower reach (868u)"
    );
}

#[test]
fn tower_same_tick_call_off_then_call_on_keeps_call_on_target() {
    let mut world = World::new();
    let origin = Vec2::from_ints(5000, 5000);
    let tower = world.spawn_unit(tower_def(1), Team::Dire, origin);
    let hero_a = seat_hero(
        &mut world,
        0,
        Team::Radiant,
        origin + Vec2::from_ints(300, 0),
    );
    let hero_b = seat_hero(
        &mut world,
        1,
        Team::Radiant,
        origin + Vec2::from_ints(400, 0),
    );
    let ally_creep = world.spawn_unit(&TARGET, Team::Radiant, origin + Vec2::from_ints(200, 0));
    let dire_hero = seat_hero(&mut world, 2, Team::Dire, origin + Vec2::from_ints(250, 0));
    world.settle();
    world.set_target(tower, hero_a);

    // Same tick: hero_a de-aggros (Call::Off), then hero_b aggros (Call::On <= 500u).
    world.rouse_bystanders(hero_a, ally_creep);
    world.rouse_bystanders(hero_b, dire_hero);
    world.tick_targeting();

    assert_eq!(
        world.target_of(tower),
        Some(hero_b),
        "same-tick Call::On after Call::Off must keep Call::On's target rather than retargeting via stale demoted"
    );
    assert_eq!(
        world.orders.get(tower).and_then(|o| o.demoted),
        None,
        "demoted is cleared on Call::On and never lingers"
    );
}

#[test]
fn tower_prioritizes_sieging_catapult_over_idle_hero_and_ignores_unseen_order_aggro() {
    let mut world = World::new();
    let origin = Vec2::from_ints(5000, 5000);
    let tower = world.spawn_unit(tower_def(1), Team::Dire, origin);
    let idle_creep = world.spawn_unit(
        &MELEE_CREEP,
        Team::Radiant,
        origin + Vec2::from_ints(200, 0),
    );
    let idle_hero = seat_hero(
        &mut world,
        0,
        Team::Radiant,
        origin + Vec2::from_ints(250, 0),
    );
    let siege = world.spawn_unit(
        &bota_core::SIEGE_CREEP,
        Team::Radiant,
        origin + Vec2::from_ints(450, 0),
    );
    let dire_hero = seat_hero(&mut world, 1, Team::Dire, origin + Vec2::from_ints(300, 0));
    world.settle();

    world.set_order(
        siege,
        crate::game::UnitOrder::Attack {
            target: tower,
            last_seen: origin,
        },
    );
    world.set_target(siege, tower);
    world.set_order(idle_creep, crate::game::UnitOrder::Stand);
    world.set_order(idle_hero, crate::game::UnitOrder::Stand);
    world.tick_targeting();
    assert_eq!(world.target_of(tower), Some(siege));

    let flags = bota_core::ModFlags(
        bota_core::ModFlags::INVISIBLE.0 | bota_core::ModFlags::TRUE_SIGHT_IMMUNE.0,
    );
    let invis = bota_core::ModifierKind::StatMod {
        effect: bota_proto::EffectId::SHADOW_DANCE,
        stackable: false,
        delta: bota_core::StatDelta::ZERO,
        flags,
    };
    world.put_modifier(
        idle_hero,
        crate::game::Modifier::new(invis, None, None, Some(300)),
    );
    world.transform.get_mut(idle_hero).unwrap().pos = origin + Vec2::from_ints(450, 0);
    world.settle();
    assert!(!world.can_see(Team::Dire, idle_hero));
    world.rouse_bystanders(idle_hero, dire_hero);
    assert_eq!(world.target_of(tower), Some(siege));

    world.modifiers.remove(idle_hero);
    world.settle();
    assert!(world.can_see(Team::Dire, idle_hero));
    world.orders.get_mut(idle_hero).unwrap().cooldown = 0;
    world.rouse_bystanders(idle_hero, dire_hero);
    assert_eq!(world.target_of(tower), Some(idle_hero));
}
