//! Turning: a body comes round at its hero's turn rate, whatever orders arrive while it does.

use bota_core::{ModifierKind, angle_delta, facing_gap, rules};

use crate::game::{Entity, World};
use bota_proto::{HeroId, ItemId, ItemSlot, Order, Target, Team, UnitKind, Vec2};

use super::support::*;

/// `MovementTurnRate` of the heroes these tests turn (KV `npc_dota_hero_*`), in tenths.
fn dota_turn_rate_tenths(hero_id: HeroId) -> u64 {
    if hero_id == HeroId::SHADOW_FIEND {
        9
    } else if hero_id == HeroId::PUDGE {
        7
    } else {
        panic!("no turn rate recorded for {hero_id:?}")
    }
}

/// π as 355/113, close to a ten-millionth: no tick count or brad below moves by it.
const PI_NUMERATOR: u64 = 355;
const PI_DENOMINATOR: u64 = 113;

/// Brads a tick the hero turns at, rounded up to a whole one as a body stores it. A
/// `MovementTurnRate` is radians per 0.03 s (Liquipedia, *Turn Rate*): over 1/30 s it is
/// `tenths / 9` radians, and a whole turn of 2π radians is 65536 brads.
fn rate_brads(hero_id: HeroId) -> i32 {
    let numerator = dota_turn_rate_tenths(hero_id) * 65_536 * PI_DENOMINATOR;
    let denominator = 9 * 2 * PI_NUMERATOR;
    i32::try_from(numerator.div_ceil(denominator)).expect("a tick turns less than a circle")
}

fn facing_of(world: &World, hero: Entity) -> u16 {
    world.transform.get(hero).expect("alive").facing.brads
}

#[test]
fn measured_quarter_and_half_turns_match_dotas_formula_before_attacking() {
    // Valve's MovementTurnRate and https://liquipedia.net/dota2/Turn_Rate:
    // time = 0.03 * angle / rate, rounded up to whole simulation ticks.
    for (hero_id, dota_rate) in [(HeroId::SHADOW_FIEND, 0.9_f64), (HeroId::PUDGE, 0.7)] {
        for (degrees, offset) in [
            (90, Vec2::from_ints(0, 120)),
            (180, Vec2::from_ints(-120, 0)),
        ] {
            let mut world = World::new();
            let hero = seated_hero(&mut world, Vec2::from_ints(6000, 6000), hero_id);
            world.transform.get_mut(hero).expect("hero").facing = bota_proto::Angle::default();
            let enemy = seat_hero(
                &mut world,
                1,
                Team::Dire,
                Vec2::from_ints(6000, 6000) + offset,
            );
            world.settle();
            let target = bota_core::facing_towards(
                world.pos(hero).expect("hero"),
                world.pos(enemy).expect("enemy"),
            );
            let seconds = 0.03 * f64::from(degrees).to_radians() / dota_rate;
            let expected = (seconds * 30.0).ceil() as u32;
            let mut trace = Vec::new();
            let mut previous = world.transform.get(hero).expect("hero").facing;
            let mut began = None;
            let mut first_permitted = None;
            let mut completed = None;
            for tick in 1..=12 {
                if tick == 1 {
                    attack_click(&mut world, enemy);
                } else {
                    world.step();
                }
                let now = world.transform.get(hero).expect("hero").facing;
                let step = bota_core::angle_delta(previous, now).abs();
                assert!(
                    step <= rate_brads(hero_id),
                    "one tick respects the hero's rate"
                );
                trace.push(now.brads);
                if facing_gap(now, target) <= rules::ATTACK_ANGLE_BRADS {
                    first_permitted.get_or_insert(tick);
                }
                if swinging(&world, hero).is_some() {
                    assert!(
                        facing_gap(now, target) <= rules::ATTACK_ANGLE_BRADS,
                        "windup waits for the allowed angle"
                    );
                    began.get_or_insert(tick);
                }
                if facing_gap(now, target) == 0 {
                    completed = Some(tick);
                    break;
                }
                previous = now;
            }
            eprintln!(
                "TURN {hero_id:?} {degrees}deg formula={seconds:.6}s expected={expected}ticks measured={completed:?} windup={began:?} facing_brads={trace:?}"
            );
            assert_eq!(
                completed,
                Some(expected),
                "full turn matches the formula at 30 Hz"
            );
            assert!(began.is_some(), "windup starts once facing permits");
            assert_eq!(
                began, first_permitted,
                "{hero_id:?} {degrees} degrees: windup begins on the first permitted tick"
            );
        }
    }
}

fn spot_beside(world: &World, hero: Entity, dx: i32, dy: i32) -> Target {
    let at = world.transform.get(hero).expect("alive").pos;
    Target::Pos(at + Vec2::from_ints(dx, dy))
}

/// Ticks a hero takes to come round from facing straight away to within the
/// 11.5 degrees a swing or a cast allows (Liquipedia, *Turn Rate*): π (180 - 11.5) / 180
/// radians at `tenths / 9` radians a tick.
fn half_turn_ticks(hero_id: HeroId) -> u32 {
    let numerator = PI_NUMERATOR * 1685 * 9;
    let denominator = PI_DENOMINATOR * 1800 * dota_turn_rate_tenths(hero_id);
    u32::try_from(numerator.div_ceil(denominator)).expect("a few ticks")
}

/// Tens of orders, sides alternating every `period` ticks: no tick turns the
/// body by more than its rate.
fn spam_orders(hero_id: HeroId, period: u32, order_of: impl Fn(Target) -> Order) {
    let mut world = World::new();
    let hero = seated_hero(&mut world, Vec2::from_ints(6000, 6000), hero_id);
    world.settle();
    let rate = rate_brads(hero_id);
    let mut before = facing_of(&world, hero);
    let mut turned = 0;
    for tick in 0..240u32 {
        if tick % period == 0 {
            let side = if (tick / period).is_multiple_of(2) {
                -1
            } else {
                1
            };
            let target = spot_beside(&world, hero, -side * 1500, side * 1500);
            seat_order(&mut world, order_of(target));
        } else {
            world.step();
        }
        let now = facing_of(&world, hero);
        let step = angle_delta(
            bota_proto::Angle { brads: before },
            bota_proto::Angle { brads: now },
        )
        .abs();
        assert!(
            step <= rate,
            "{hero_id:?}: tick {tick} turned {step} brads, more than its rate {rate}"
        );
        turned += step;
        before = now;
    }
    assert!(turned > 0, "the body did turn");
}

#[test]
fn move_orders_every_tick_never_snap_the_facing() {
    for hero in [HeroId::SHADOW_FIEND, HeroId::PUDGE] {
        for period in [1, 2, 3, 5] {
            spam_orders(hero, period, |target| Order::Move { target });
        }
    }
}

#[test]
fn attack_move_and_stop_orders_never_snap_the_facing() {
    for hero in [HeroId::SHADOW_FIEND, HeroId::PUDGE] {
        for period in [1, 2, 3] {
            spam_orders(hero, period, |target| Order::Attack { target });
        }
    }
}

#[test]
fn a_hero_sent_the_other_way_comes_round_in_dotas_time_and_walks_off_after() {
    // Dota 7.42: a unit turns `MovementTurnRate` radians every 0.03 s and
    // begins walking as soon as yaw error enters ~115° (MOVE_ANGLE_BRADS = 2.0 rad).
    for (hero_id, dota_rate) in [(HeroId::SHADOW_FIEND, 0.9_f64), (HeroId::PUDGE, 0.7)] {
        let mut world = World::new();
        let hero = seated_hero(&mut world, Vec2::from_ints(6000, 6000), hero_id);
        world.transform.get_mut(hero).expect("alive").facing = bota_proto::Angle::default();
        world.settle();
        let start = world.transform.get(hero).expect("alive").pos;
        let radians_a_tick = dota_rate * (1.0 / 30.0) / 0.03;
        let move_cone_rad = f64::from(rules::MOVE_ANGLE_BRADS) * std::f64::consts::TAU / 65536.0;
        let to_walk = (std::f64::consts::PI - move_cone_rad) / radians_a_tick;
        let expected = to_walk.ceil() as u32;
        let mut stood = 0u32;
        let target = spot_beside(&world, hero, -2000, 0);
        seat_order(&mut world, Order::Move { target });
        while world.transform.get(hero).expect("alive").pos == start {
            world.step();
            stood += 1;
            assert!(stood < 60, "{hero_id:?} never set off");
        }
        // The order's own tick and the tick of the first step bracket it.
        assert!(
            (stood + 1).abs_diff(expected) <= 1,
            "{hero_id:?} stood {stood} ticks, Dota's 115-deg move-start turn takes {expected}"
        );
    }
}

#[test]
fn stop_and_move_orders_alternating_never_snap_the_facing() {
    for hero in [HeroId::SHADOW_FIEND, HeroId::PUDGE] {
        let mut world = World::new();
        let id = seated_hero(&mut world, Vec2::from_ints(6000, 6000), hero);
        world.settle();
        let rate = rate_brads(hero);
        let mut before = facing_of(&world, id);
        for tick in 0..120i32 {
            let order = match tick % 3 {
                0 => Order::Move {
                    target: spot_beside(&world, id, -1500 * (1 - tick % 2 * 2), 700),
                },
                1 => Order::Move {
                    target: Target::None,
                },
                _ => Order::Attack {
                    target: Target::None,
                },
            };
            seat_order(&mut world, order);
            let now = facing_of(&world, id);
            let step = angle_delta(
                bota_proto::Angle { brads: before },
                bota_proto::Angle { brads: now },
            )
            .abs();
            assert!(step <= rate, "{hero:?}: tick {tick} turned {step}");
            before = now;
        }
    }
}

/// Casts slot 0 at a spot straight behind the caster and returns the ticks
/// that passed before the cast point began, and how far off the aim it
/// faced then.
fn turn_before_a_cast(hero_id: HeroId, spot: Vec2) -> (u32, u16) {
    let mut world = World::new();
    let hero = seated_hero(&mut world, Vec2::from_ints(6000, 6000), hero_id);
    world.transform.get_mut(hero).expect("alive").facing = bota_proto::Angle::default();
    set_level(&mut world, hero, 0, 1);
    world.settle();
    world.fill_pools(hero);
    let rate = rate_brads(hero_id);
    let mut before = facing_of(&world, hero);
    cast(&mut world, 0, Target::Pos(spot));
    let mut ticks = 1;
    while !world.is_casting(hero) {
        let now = facing_of(&world, hero);
        let step = angle_delta(
            bota_proto::Angle { brads: before },
            bota_proto::Angle { brads: now },
        )
        .abs();
        assert!(step <= rate, "{hero_id:?} turned {step} in a tick");
        before = now;
        world.step();
        ticks += 1;
        assert!(ticks < 60, "{hero_id:?} never began its cast");
    }
    let wanted = bota_core::facing_towards(world.pos(hero).expect("alive"), spot);
    let gap = facing_gap(world.transform.get(hero).expect("alive").facing, wanted);
    (ticks, gap)
}

#[test]
fn a_cast_aimed_behind_the_caster_begins_once_it_has_come_round() {
    // Dota turns a caster to its aim before the cast point starts.
    for hero in [HeroId::SHADOW_FIEND, HeroId::PUDGE] {
        let (ticks, gap) = turn_before_a_cast(hero, Vec2::from_ints(5500, 6000));
        assert!(
            gap <= rules::ATTACK_ANGLE_BRADS,
            "{hero:?} began its cast {gap} brads off its aim"
        );
        assert!(
            ticks >= half_turn_ticks(hero),
            "{hero:?} began its cast after {ticks} ticks, before it could have come round"
        );
    }
}

#[test]
fn attack_orders_on_creeps_either_side_never_snap_the_facing() {
    use bota_core::MELEE_CREEP;
    use bota_proto::Team;
    for hero_id in [HeroId::SHADOW_FIEND, HeroId::PUDGE] {
        let mut world = World::new();
        let hero = seated_hero(&mut world, Vec2::from_ints(6000, 6000), hero_id);
        let east = world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(6200, 6000));
        let west = world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5800, 6000));
        world.settle();
        let rate = rate_brads(hero_id);
        let mut before = facing_of(&world, hero);
        for tick in 0..90u32 {
            let on = if (tick / 2).is_multiple_of(2) {
                west
            } else {
                east
            };
            attack_click(&mut world, on);
            let now = facing_of(&world, hero);
            let step = angle_delta(
                bota_proto::Angle { brads: before },
                bota_proto::Angle { brads: now },
            )
            .abs();
            assert!(step <= rate, "{hero_id:?}: tick {tick} turned {step}");
            before = now;
        }
    }
}

/// Steps the world until `done` holds, and answers the ticks that took,
/// counting the tick an order was given in as the first; no tick on the
/// way turns the hero by more than its rate.
fn ticks_turning_until(
    world: &mut World,
    hero: Entity,
    rate: i32,
    done: impl Fn(&World) -> bool,
) -> u32 {
    let mut before = facing_of(world, hero);
    let mut ticks = 1;
    loop {
        let now = facing_of(world, hero);
        let step = angle_delta(
            bota_proto::Angle { brads: before },
            bota_proto::Angle { brads: now },
        )
        .abs();
        assert!(
            step <= rate,
            "tick {ticks} turned {step} brads, more than the rate {rate}"
        );
        before = now;
        if done(world) {
            return ticks;
        }
        world.step();
        ticks += 1;
        assert!(ticks < 60, "never done");
    }
}

#[test]
fn an_attack_ordered_from_behind_in_reach_swings_only_once_come_round_at_the_rate() {
    // Liquipedia, *Turn Rate*: a unit attacking a target first turns until
    // it faces it within 11.5 degrees, then begins its attack point.
    for hero_id in [HeroId::SHADOW_FIEND, HeroId::PUDGE] {
        let mut world = World::new();
        let hero = seated_hero(&mut world, Vec2::from_ints(6000, 6000), hero_id);
        world.transform.get_mut(hero).expect("alive").facing = bota_proto::Angle::default();
        let enemy = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(5880, 6000));
        world.settle();
        let away = facing_gap(
            world.transform.get(hero).expect("alive").facing,
            bota_core::facing_towards(
                world.pos(hero).expect("alive"),
                world.pos(enemy).expect("alive"),
            ),
        );
        assert_eq!(away, 32768, "{hero_id:?} starts with its back to the enemy");
        attack_click(&mut world, enemy);
        let ticks = ticks_turning_until(&mut world, hero, rate_brads(hero_id), |world| {
            swinging(world, hero).is_some()
        });
        assert_eq!(
            ticks,
            half_turn_ticks(hero_id),
            "{hero_id:?} began its attack point after {ticks} ticks; its turn rate takes {}",
            half_turn_ticks(hero_id)
        );
        let gap = facing_gap(
            world.transform.get(hero).expect("alive").facing,
            bota_core::facing_towards(
                world.pos(hero).expect("alive"),
                world.pos(enemy).expect("alive"),
            ),
        );
        assert!(
            gap <= rules::ATTACK_ANGLE_BRADS,
            "{hero_id:?} swung {gap} brads off its target"
        );
    }
}

#[test]
fn a_blink_aimed_behind_goes_off_only_once_the_hero_has_come_round() {
    // Dota turns a hero to the blink's direction before it blinks (Blink
    // Dagger changelog, 18 Jan 2011: "Heroes using the item's ability now
    // turn to face the blink direction"), though Blink has no cast point;
    // only an immediate item (a Healing Salve, a Clarity) goes off unturned.
    for hero_id in [HeroId::SHADOW_FIEND, HeroId::PUDGE] {
        let mut world = World::new();
        let hero = seated_hero(&mut world, Vec2::from_ints(6000, 6000), hero_id);
        world.transform.get_mut(hero).expect("alive").facing = bota_proto::Angle::default();
        hand_item(&mut world, hero, ItemId::BLINK_DAGGER, 0);
        world.settle();
        let start = world.pos(hero).expect("alive");
        let aim = start - Vec2::from_ints(600, 0);
        let rate = rate_brads(hero_id);
        let mut before = facing_of(&world, hero);
        seat_order(
            &mut world,
            Order::Use {
                slot: ItemSlot(0),
                target: Target::Pos(aim),
            },
        );
        let mut ticks = 1;
        while world.pos(hero) == Some(start) {
            let now = facing_of(&world, hero);
            let step = angle_delta(
                bota_proto::Angle { brads: before },
                bota_proto::Angle { brads: now },
            )
            .abs();
            assert!(
                step <= rate,
                "tick {ticks} turned {step} brads, more than the rate {rate}"
            );
            before = now;
            world.step();
            ticks += 1;
            assert!(ticks < 60, "never blinked");
        }
        assert_eq!(
            ticks,
            half_turn_ticks(hero_id),
            "{hero_id:?} blinked after {ticks} ticks; its turn rate takes {}",
            half_turn_ticks(hero_id)
        );
        let gap = facing_gap(
            world.transform.get(hero).expect("alive").facing,
            bota_core::facing_towards(start, aim),
        );
        assert_eq!(gap, 0, "{hero_id:?} faces blink direction on landing");
    }
}

#[test]
fn a_rooted_hero_comes_round_to_a_ward_placed_behind_and_places_it() {
    // A root stops the walk, not the turn: the hero turns where it stands
    // and the ward goes down once it faces the spot.
    for hero_id in [HeroId::SHADOW_FIEND, HeroId::PUDGE] {
        let mut world = World::new();
        let hero = seated_hero(&mut world, Vec2::from_ints(6000, 6000), hero_id);
        world.transform.get_mut(hero).expect("alive").facing = bota_proto::Angle::default();
        hand_item(&mut world, hero, ItemId::OBSERVER_WARD, 1);
        world.settle();
        put_on(&mut world, hero, ModifierKind::Rooted, 300);
        let spot = world.pos(hero).expect("alive") - Vec2::from_ints(300, 0);
        seat_order(
            &mut world,
            Order::Use {
                slot: ItemSlot(0),
                target: Target::Pos(spot),
            },
        );
        let ward_stands = |world: &World| {
            world
                .entities
                .iter()
                .any(|entity| world.kind.get(entity) == Some(&UnitKind::Ward))
        };
        let ticks = ticks_turning_until(&mut world, hero, rate_brads(hero_id), ward_stands);
        assert_eq!(
            ticks,
            half_turn_ticks(hero_id),
            "{hero_id:?} placed its ward after {ticks} ticks; its turn rate takes {}",
            half_turn_ticks(hero_id)
        );
        assert!(world.rooted(hero), "{hero_id:?} was rooted all the while");
    }
}

#[test]
fn io_casts_items_and_attacks_without_turning_while_walking_turns() {
    let mut world = World::new();
    let origin = Vec2::from_ints(6000, 6000);
    let io = seated_hero(&mut world, origin, HeroId::WISP);
    let foe = seat_hero(&mut world, 1, Team::Dire, origin - Vec2::from_ints(300, 0));
    world.transform.get_mut(io).expect("alive").facing = bota_proto::Angle::default();
    hand_item(&mut world, io, ItemId::OBSERVER_WARD, 1);
    world.settle();

    // Placing a ward behind Io succeeds immediately without turning.
    seat_order(
        &mut world,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(origin - Vec2::from_ints(200, 0)),
        },
    );
    world.step();
    assert!(
        world
            .entities
            .iter()
            .any(|e| world.kind.get(e) == Some(&UnitKind::Ward)),
        "Io places ward behind itself immediately without turning"
    );
    assert_eq!(facing_of(&world, io), 0, "Io did not turn to use item");

    // Starting an attack behind Io does not require turning.
    attack_click(&mut world, foe);
    world.step();
    assert_eq!(facing_of(&world, io), 0, "Io did not turn to attack");

    // Walking west still turns Io normally.
    seat_order(
        &mut world,
        Order::Move {
            target: Target::Pos(origin - Vec2::from_ints(600, 0)),
        },
    );
    world.step();
    assert_ne!(facing_of(&world, io), 0, "Io still turns when walking");
}

#[test]
fn kez_shodo_sai_parry_locks_facing_while_rooted_and_casting() {
    use super::hero_harness::HeroTestFixture;
    use bota_proto::{AbilityId, Angle};

    let mut fx = HeroTestFixture::new(HeroId::KEZ, 400);
    fx.set_level_and_skills(fx.hero, 7, [1, 1, 1, 1]);
    fx.cast_hero_projected(AbilityId::SWITCH_DISCIPLINE, Target::None);
    fx.step(2);
    fx.world.transform.get_mut(fx.hero).expect("kez").facing = Angle::default();
    let aim_east = fx.pos(fx.hero) + Vec2::from_ints(200, 0);
    fx.cast_hero_projected(AbilityId::SHODO_SAI, Target::Pos(aim_east));
    fx.step(2);
    assert!(fx.world.is_kez_parrying(fx.hero));
    let locked = facing_of(&fx.world, fx.hero);

    put_on(&mut fx.world, fx.hero, ModifierKind::Rooted, 60);
    fx.world.transform.get_mut(fx.foe).expect("foe").pos =
        fx.pos(fx.hero) - Vec2::from_ints(300, 0);
    fx.world.refresh_sight();
    fx.cast_hero_projected(
        AbilityId::TALON_TOSS,
        Target::Unit(crate::game::wire_id(fx.foe)),
    );
    fx.step(4);
    assert_eq!(
        facing_of(&fx.world, fx.hero),
        locked,
        "Shodo Sai parry must hold facing orientation while rooted and casting"
    );
}

#[test]
fn map_buildings_attack_behind_without_changing_their_placed_facing() {
    use crate::game::Place;
    for def in bota_core::TOWERS
        .iter()
        .chain(std::iter::once(&bota_core::FOUNTAIN))
    {
        for offset in [
            Vec2::from_ints(-300, 0),
            Vec2::from_ints(0, -300),
            Vec2::from_ints(0, 300),
        ] {
            let mut world = World::new();
            let at = Vec2::from_ints(5000, 5000);
            let building =
                world.spawn_building(def, Team::Radiant, at, Place::Tower { lane: 0, tier: 1 });
            let enemy = world.spawn_creep(&bota_core::MELEE_CREEP, Team::Dire, at + offset, 0, 0);
            world.transform.get_mut(building).expect("building").facing =
                bota_proto::Angle { brads: 1234 };
            world.settle();
            assert!(
                world.acts_without_turning(building),
                "fixed classes use the shared facing-independent action gate"
            );
            let before = world.health.get(enemy).expect("enemy").hp;
            world.set_target(building, enemy);
            world.set_order(
                building,
                crate::game::UnitOrder::Attack {
                    target: enemy,
                    last_seen: at + offset,
                },
            );
            world.step();
            if def.kind == UnitKind::Tower {
                assert_eq!(
                    swinging(&world, building),
                    Some(enemy),
                    "tower at {offset:?} starts attacking behind itself on the first tick"
                );
            }
            for _ in 0..90 {
                world.step();
            }
            assert_eq!(
                facing_of(&world, building),
                1234,
                "the map orientation survives attacks"
            );
            assert!(
                world
                    .health
                    .get(enemy)
                    .is_none_or(|health| health.hp < before),
                "the building released an attack"
            );
        }
    }
}

/// An immobile ward facing east with an enemy 300 west of it, set on the enemy, before its
/// first step.
fn ward_with_an_enemy_behind(def: &'static bota_core::UnitDef) -> (World, Entity) {
    let mut world = World::new();
    let at = Vec2::from_ints(5000, 5000);
    let ward = world.spawn_creep(def, Team::Radiant, at, 0, 0);
    let enemy = world.spawn_creep(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        at + Vec2::from_ints(-300, 0),
        0,
        0,
    );
    world.transform.get_mut(ward).expect("ward").facing = bota_proto::Angle::default();
    world.settle();
    assert!(
        !world.acts_without_turning(ward),
        "immobile attack wards turn toward their targets"
    );
    world.set_target(ward, enemy);
    world.set_order(
        ward,
        crate::game::UnitOrder::Attack {
            target: enemy,
            last_seen: at + Vec2::from_ints(-300, 0),
        },
    );
    (world, ward)
}

#[test]
fn immobile_plague_ward_still_turns_before_attacking() {
    let (mut world, ward) =
        ward_with_an_enemy_behind(&bota_core::heroes::venomancer::PLAGUE_WARD_UNIT);
    world.step();
    assert!(
        swinging(&world, ward).is_none(),
        "MOVE_NONE does not remove the facing requirement"
    );
    for _ in 0..12 {
        world.step();
    }
    assert_ne!(
        facing_of(&world, ward),
        0,
        "stationary attack wards turn toward targets"
    );
}

#[test]
fn serpent_ward_starts_its_swing_at_once_and_turns_while_it_winds_up() {
    // Dota 7.42a, measured on the server with ten wards that each had to turn between 1 and
    // 171 degrees: every ward launched 0.3 s after it took its target, however far it turned.
    let (mut world, ward) =
        ward_with_an_enemy_behind(&bota_core::heroes::shadow_shaman::SERPENT_WARD_UNIT);
    world.step();
    assert!(
        swinging(&world, ward).is_some(),
        "a Serpent Ward does not wait for its turn before it swings"
    );
    for _ in 0..12 {
        world.step();
    }
    assert_ne!(
        facing_of(&world, ward),
        0,
        "the Serpent Ward turns toward its target during the swing"
    );
}
