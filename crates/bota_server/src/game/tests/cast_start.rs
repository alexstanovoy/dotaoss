//! Cast start: a caster that has to turn to its aim begins the cast while still coming round.
//!
//! Dota's server settles once, the first tick the cast is in reach, how far off its aim the
//! caster may still be and begin: the further round it was ordered, and the faster it turns, the
//! further off. The cast begins on the first tick that starts within that. The ticks below are
//! Dota's own, from a probe that orders one cast at a point `degrees` round from the caster's
//! facing and reads the tick its cast begins (a Blink Dagger moves the hero, a Meat Hook's cast
//! point opens); the held gaps are from a second probe that sets the caster's facing to `held`
//! degrees short of the point every tick and bisects `held` to the one the cast still begins at
//! (`evidence/periodic/probe_tol*.log`).
#![allow(
    clippy::float_arithmetic,
    reason = "the probe's angles are measured in degrees, to a hundredth"
)]

use bota_core::{facing_gap, facing_towards, rules};
use bota_proto::{Angle, HeroId, ItemId, ItemSlot, Order, Target, Vec2};

use super::support::*;
use super::turning::turn_before_a_cast;
use crate::game::{Entity, World};

const START: Vec2 = Vec2::from_ints(6000, 6000);

/// The point `degrees` round from a facing of zero, `distance` away from where the caster stands.
fn spot_round(degrees: i32, distance: f64) -> Vec2 {
    let radians = f64::from(degrees).to_radians();
    Vec2::from_ints(
        6000 + (distance * radians.cos()).round() as i32,
        6000 + (distance * radians.sin()).round() as i32,
    )
}

/// The brads of `degrees`, to the nearest.
fn brads_nearest(degrees: f64) -> u16 {
    (degrees * 65536.0 / 360.0).round() as i32 as u16
}

/// A hero with a Blink Dagger in its first slot, facing `degrees` round from a point due east of
/// it, and that point.
fn blinker(hero_id: HeroId, degrees: f64) -> (World, Entity, Vec2) {
    let mut world = World::new();
    let hero = seated_hero(&mut world, START, hero_id);
    world.transform.get_mut(hero).expect("alive").facing = Angle {
        brads: brads_nearest(-degrees),
    };
    hand_item(&mut world, hero, ItemId::BLINK_DAGGER, 0);
    world.settle();
    (world, hero, START + Vec2::from_ints(700, 0))
}

fn blink_order(spot: Vec2) -> Order {
    Order::Use {
        slot: ItemSlot(0),
        target: Target::Pos(spot),
    }
}

/// The tick, counted from the order's own, a hero ordered to blink to a point `degrees` round
/// from its facing goes.
fn blink_start(hero_id: HeroId, degrees: i32) -> u32 {
    let (mut world, hero, spot) = blinker(hero_id, f64::from(degrees));
    let start = world.pos(hero).expect("alive");
    seat_order(&mut world, blink_order(spot));
    let mut tick = 1;
    while world.pos(hero) == Some(start) {
        world.step();
        tick += 1;
        assert!(tick < 60, "{hero_id:?} never blinked to {degrees} degrees");
    }
    tick
}

fn assert_blink_starts(hero_id: HeroId, measured: &[(i32, u32)]) {
    for &(degrees, tick) in measured {
        assert_eq!(
            blink_start(hero_id, degrees),
            tick,
            "{hero_id:?} blinking to {degrees} degrees round"
        );
    }
}

/// Dota's server, a Shadow Fiend (turn rate 0.9) and the Blink Dagger.
#[test]
fn shadow_fiend_blinks_on_the_tick_dotas_server_measured_at_every_angle() {
    assert_blink_starts(
        HeroId::SHADOW_FIEND,
        &[
            (20, 2),
            (46, 2),
            (49, 2),
            (51, 2),
            (52, 2),
            (53, 2),
            (56, 2),
            (60, 2),
            (90, 3),
            (106, 3),
            (109, 3),
            (110, 3),
            (111, 3),
            (112, 3),
            (114, 3),
            (135, 3),
            (165, 4),
            (167, 4),
            (169, 4),
            (170, 4),
            (171, 4),
            (173, 4),
            (175, 4),
            (178, 4),
            (180, 4),
        ],
    );
}

/// Dota's server, a Juggernaut (0.6): nine angles of the Blink Dagger, and the angles round the
/// ones where the start slips a tick for the Town Portal Scroll, which begins by the same rule.
#[test]
fn juggernaut_blinks_on_the_tick_dotas_server_measured_at_every_angle() {
    assert_blink_starts(
        HeroId::JUGGERNAUT,
        &[
            (-170, 5),
            (-90, 3),
            (20, 2),
            (36, 2),
            (46, 2),
            (49, 2),
            (51, 3),
            (52, 3),
            (53, 3),
            (56, 3),
            (60, 3),
            (93, 3),
            (106, 4),
            (109, 4),
            (110, 4),
            (111, 4),
            (112, 4),
            (114, 4),
            (120, 4),
            (150, 4),
            (165, 5),
            (167, 5),
            (169, 5),
            (170, 5),
            (171, 5),
            (173, 5),
            (178, 5),
            (180, 5),
        ],
    );
}

/// Dota's server, a Pudge (0.7) and the Blink Dagger.
#[test]
fn pudge_blinks_on_the_tick_dotas_server_measured_at_every_angle() {
    assert_blink_starts(
        HeroId::PUDGE,
        &[
            (20, 2),
            (30, 2),
            (45, 2),
            (60, 3),
            (90, 3),
            (112, 3),
            (135, 4),
            (157, 4),
        ],
    );
}

/// Dota's server, a Mars (0.8) and the Blink Dagger.
#[test]
fn mars_blinks_on_the_tick_dotas_server_measured_at_the_angles_it_agreed_on() {
    assert_blink_starts(
        HeroId::MARS,
        &[
            (20, 2),
            (30, 2),
            (45, 2),
            (75, 3),
            (112, 3),
            (157, 4),
            (175, 4),
        ],
    );
}

/// Dota's server, a Kez (1.0, the fastest of the heroes) and the Blink Dagger.
#[test]
fn kez_blinks_on_the_tick_dotas_server_measured_at_every_angle() {
    assert_blink_starts(
        HeroId::KEZ,
        &[
            (20, 2),
            (30, 2),
            (45, 2),
            (75, 2),
            (90, 3),
            (112, 3),
            (157, 3),
            (175, 3),
        ],
    );
}

/// Dota's server, three heroes off their aim by no more than a first step of the turn and a
/// little over it (`evidence/periodic/probe_tol5.log`, three trials of each): within 11.5 degrees
/// of the aim a cast begins at once whatever the rate, and from a degree or two beyond what the
/// first step takes up, a tick later; the Juggernaut (0.6) turns off sooner than the Shadow Fiend
/// (0.9) and Kez (1.0), who go at 19 degrees where he waits at 17.
#[test]
fn a_blink_a_first_step_of_the_turn_off_goes_at_once_and_one_beyond_it_a_tick_later() {
    for (hero_id, goes_at_once, waits_a_tick) in [
        (
            HeroId::JUGGERNAUT,
            &[4, 8, 10, 12, 13, 14, 15, 16][..],
            &[17, 18, 20][..],
        ),
        (
            HeroId::SHADOW_FIEND,
            &[4, 8, 10, 12, 13, 14, 15, 16, 17, 18][..],
            &[20][..],
        ),
        (
            HeroId::KEZ,
            &[4, 8, 10, 12, 13, 14, 15, 16, 17, 18][..],
            &[20][..],
        ),
    ] {
        for &degrees in goes_at_once {
            assert_eq!(
                blink_start(hero_id, degrees),
                1,
                "{hero_id:?} blinking to {degrees} degrees round"
            );
        }
        for &degrees in waits_a_tick {
            assert_eq!(
                blink_start(hero_id, degrees),
                2,
                "{hero_id:?} blinking to {degrees} degrees round"
            );
        }
    }
}

/// A Juggernaut at its fountain's side of the map with a Town Portal Scroll, facing `degrees`
/// round from the fountain.
fn reader_facing_away(degrees: i32) -> (World, Entity) {
    let mut world = World::new();
    let hero = seated_hero(&mut world, START, HeroId::JUGGERNAUT);
    let fountain = bota_core::fountain_pos(world.map, bota_proto::Team::Radiant);
    world.spawn_unit(&bota_core::FOUNTAIN, bota_proto::Team::Radiant, fountain);
    let scroll = crate::game::ItemStack::free_scroll(bota_proto::SlotId(0), world.tick);
    world
        .inventory
        .get_mut(hero)
        .expect("the hero's bag")
        .receive(scroll);
    world.settle();
    let toward = facing_towards(world.pos(hero).expect("alive"), fountain);
    world.transform.get_mut(hero).expect("alive").facing = Angle {
        brads: toward.brads.wrapping_sub(brads_nearest(f64::from(degrees))),
    };
    (world, hero)
}

/// The tick, counted from the order's own, the channel of a scroll read at the fountain begins.
fn scroll_start(degrees: i32) -> u32 {
    let (mut world, hero) = reader_facing_away(degrees);
    seat_order(
        &mut world,
        Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::None,
        },
    );
    let mut tick = 1;
    let channelling = |world: &World| {
        world
            .view(bota_proto::Team::Radiant)
            .unit(crate::game::wire_id(hero))
            .and_then(|unit| unit.town_portal.as_ref().map(|scroll| scroll.cooldown_left))
            .is_some_and(|cooldown| cooldown > 0)
    };
    while !channelling(&world) {
        world.step();
        tick += 1;
        assert!(tick < 60, "the scroll never began at {degrees} degrees");
    }
    tick
}

/// Dota's server, a Juggernaut reading a Town Portal Scroll: the channel begins on the tick a
/// Blink Dagger goes at the same angle round to the fountain, the cast starting by one rule
/// (`evidence/periodic/probe_tp5.log`, `probe_tp6.log`).
#[test]
fn a_town_portal_scroll_begins_its_channel_on_the_tick_dotas_server_measured_at_every_angle() {
    for (degrees, tick) in [
        (-170, 5),
        (-90, 3),
        (20, 2),
        (36, 2),
        (46, 2),
        (49, 2),
        (51, 3),
        (53, 3),
        (56, 3),
        (60, 3),
        (93, 3),
        (106, 4),
        (112, 4),
        (120, 4),
        (150, 4),
        (165, 5),
        (173, 5),
        (180, 5),
    ] {
        assert_eq!(
            scroll_start(degrees),
            tick,
            "a Juggernaut reading a scroll with the fountain {degrees} degrees round"
        );
    }
}

/// Dota's server, a Pudge's Meat Hook: the cast point opens on these ticks, the same ones the
/// Blink Dagger goes on, and the facing keeps turning through the cast point to the aim.
#[test]
fn pudge_opens_the_hook_cast_point_on_the_tick_dotas_server_measured_at_every_angle() {
    for (degrees, tick) in [
        (-170, 4),
        (-90, 3),
        (20, 2),
        (36, 2),
        (46, 2),
        (49, 2),
        (51, 2),
        (52, 2),
        (53, 2),
        (56, 3),
        (60, 3),
        (93, 3),
        (106, 3),
        (110, 3),
        (111, 3),
        (112, 3),
        (114, 3),
        (120, 4),
        (150, 4),
        (165, 4),
        (167, 4),
        (169, 4),
        (170, 4),
        (171, 4),
        (173, 4),
        (178, 5),
        (180, 5),
    ] {
        let (began, _) = turn_before_a_cast(HeroId::PUDGE, spot_round(degrees, 800.0));
        assert_eq!(began, tick, "the hook aimed {degrees} degrees round");
    }
}

#[test]
fn a_hook_aimed_behind_goes_on_turning_through_its_cast_point_until_it_faces_the_aim() {
    // Dota's server: 180 degrees round, the cast point opens on the fifth tick with 75 degrees
    // to go, and the facing is complete on the tenth (`probe_tp5`).
    let mut world = World::new();
    let hero = seated_hero(&mut world, START, HeroId::PUDGE);
    world.transform.get_mut(hero).expect("alive").facing = Angle::default();
    set_level(&mut world, hero, 0, 1);
    world.settle();
    world.fill_pools(hero);
    let spot = spot_round(180, 800.0);
    cast(&mut world, 0, Target::Pos(spot));
    let aim = facing_towards(world.pos(hero).expect("alive"), spot);
    let mut complete = None;
    for tick in 1..=14 {
        let gap = facing_gap(world.transform.get(hero).expect("alive").facing, aim);
        if gap == 0 && complete.is_none() {
            complete = Some(tick);
        }
        if tick == 5 {
            assert!(world.is_casting(hero), "the cast point is open on tick 5");
            assert!(
                gap > rules::ATTACK_ANGLE_BRADS,
                "and the facing is still {gap} brads off"
            );
        }
        world.step();
    }
    assert_eq!(complete, Some(10), "the tick the facing is complete");
}

/// The tick a hero ordered to blink `degrees` round goes when its facing is set `held` degrees
/// short of the point every tick after the order, as the probe does; none if it has not gone in
/// six ticks.
fn blink_start_held(hero_id: HeroId, degrees: i32, held_brads: u16) -> Option<u32> {
    let (mut world, hero, spot) = blinker(hero_id, f64::from(degrees));
    let start = world.pos(hero).expect("alive");
    seat_order(&mut world, blink_order(spot));
    for tick in 2..=6 {
        if world.pos(hero) != Some(start) {
            return Some(tick - 1);
        }
        let aim = facing_towards(world.pos(hero).expect("alive"), spot);
        world.transform.get_mut(hero).expect("alive").facing = Angle {
            brads: aim.brads.wrapping_sub(held_brads),
        };
        world.step();
    }
    (world.pos(hero) != Some(start)).then_some(6)
}

fn brads_of_degrees(degrees: f64, round_up: bool) -> u16 {
    let brads = degrees * 65536.0 / 360.0;
    (if round_up {
        brads.ceil()
    } else {
        brads.floor()
    }) as u16
}

/// How far the probe's brackets may be off, in degrees: a frame that comes late in a loaded
/// server moves one trial's reading by that much, and the same gap read twice shows it.
const PROBE_NOISE_DEGREES: f64 = 0.1;

/// Dota's server: how far short of its point a hero's facing is held, in degrees, from the
/// largest gap the Blink Dagger still goes at, on the first tick after the held one, to the
/// smallest it does not go at in six ticks. Measured for each (hero, degrees round) as a bracket.
#[test]
fn a_blink_goes_at_the_held_gap_dotas_server_measured_and_not_beyond_it() {
    for (hero_id, degrees, goes_at, holds_at) in [
        (HeroId::JUGGERNAUT, 20, 18.281, 18.291),
        (HeroId::JUGGERNAUT, 30, 23.921, 23.936),
        (HeroId::JUGGERNAUT, 45, 32.388, 32.410),
        (HeroId::JUGGERNAUT, 60, 41.191, 41.221),
        (HeroId::JUGGERNAUT, 75, 49.988, 50.024),
        (HeroId::JUGGERNAUT, 90, 58.799, 58.843),
        (HeroId::JUGGERNAUT, 112, 71.094, 71.148),
        (HeroId::JUGGERNAUT, 135, 83.979, 84.045),
        (HeroId::JUGGERNAUT, 157, 96.898, 96.975),
        (HeroId::JUGGERNAUT, 175, 107.410, 107.495),
        (HeroId::PUDGE, 20, 18.672, 18.682),
        (HeroId::PUDGE, 30, 24.756, 24.771),
        (HeroId::PUDGE, 45, 33.882, 33.904),
        (HeroId::PUDGE, 60, 43.359, 43.389),
        (HeroId::PUDGE, 75, 52.881, 52.917),
        (HeroId::PUDGE, 90, 62.314, 62.358),
        (HeroId::PUDGE, 112, 75.852, 75.906),
        (HeroId::PUDGE, 135, 89.978, 90.044),
        (HeroId::PUDGE, 157, 103.721, 103.798),
        (HeroId::PUDGE, 175, 115.015, 115.100),
        (HeroId::MARS, 20, 19.072, 19.082),
        (HeroId::MARS, 30, 25.605, 25.620),
        (HeroId::MARS, 45, 35.398, 35.420),
        (HeroId::MARS, 60, 45.586, 45.615),
        (HeroId::MARS, 75, 55.774, 55.811),
        (HeroId::MARS, 90, 65.962, 66.006),
        (HeroId::MARS, 112, 80.664, 80.719),
        (HeroId::MARS, 135, 95.977, 96.042),
        (HeroId::MARS, 157, 110.621, 110.697),
        (HeroId::MARS, 175, 122.620, 122.705),
        (HeroId::SHADOW_FIEND, 20, 19.473, 19.482),
        (HeroId::SHADOW_FIEND, 30, 26.440, 26.455),
        (HeroId::SHADOW_FIEND, 45, 36.892, 36.914),
        (HeroId::SHADOW_FIEND, 60, 47.783, 47.813),
        (HeroId::SHADOW_FIEND, 75, 58.667, 58.704),
        (HeroId::SHADOW_FIEND, 90, 69.565, 69.609),
        (HeroId::SHADOW_FIEND, 112, 85.422, 85.477),
        (HeroId::SHADOW_FIEND, 135, 101.975, 102.041),
        (HeroId::SHADOW_FIEND, 157, 117.520, 117.597),
        (HeroId::SHADOW_FIEND, 175, 130.225, 130.310),
        (HeroId::KEZ, 20, 19.863, 19.873),
        (HeroId::KEZ, 30, 27.275, 27.290),
        (HeroId::KEZ, 45, 38.386, 38.408),
        (HeroId::KEZ, 60, 49.980, 50.010),
        (HeroId::KEZ, 75, 61.597, 61.633),
        (HeroId::KEZ, 90, 73.169, 73.213),
        (HeroId::KEZ, 112, 90.180, 90.234),
        (HeroId::KEZ, 135, 107.974, 108.040),
        (HeroId::KEZ, 157, 124.419, 124.496),
        (HeroId::KEZ, 175, 137.830, 137.915),
    ] {
        let (goes_at, holds_at) = (
            goes_at - PROBE_NOISE_DEGREES,
            holds_at + PROBE_NOISE_DEGREES,
        );
        assert_eq!(
            blink_start_held(hero_id, degrees, brads_of_degrees(goes_at, false)),
            Some(2),
            "{hero_id:?} held {goes_at} degrees short of a point {degrees} round"
        );
        assert_eq!(
            blink_start_held(hero_id, degrees, brads_of_degrees(holds_at, true)),
            None,
            "{hero_id:?} held {holds_at} degrees short of a point {degrees} round"
        );
    }
}

#[test]
fn a_hero_goes_on_turning_to_the_blink_after_it_has_gone_at_the_rate_dotas_server_measured() {
    // Dota's server, a Juggernaut blinking to a point straight behind: the blink goes on the
    // fifth tick, with 100 degrees still to turn, and the facing goes on round at the rate to
    // the point (`probe_tp5`: yaw of 14.81, then 21.6 a tick, 9.07 and 10.32 left).
    let (mut world, hero, spot) = blinker(HeroId::JUGGERNAUT, 180.0);
    let from = brads_nearest(180.0);
    let mut turned = Vec::new();
    seat_order(&mut world, blink_order(spot));
    for _ in 0..10 {
        let facing = world.transform.get(hero).expect("alive").facing.brads;
        turned.push(f64::from(facing.wrapping_sub(from)) * 360.0 / 65536.0);
        world.step();
    }
    let around = |degrees: f64| {
        (if degrees > 180.0 {
            degrees - 360.0
        } else {
            degrees
        })
        .abs()
    };
    let probe = [
        14.81, 36.41, 58.01, 79.61, 101.21, 122.81, 144.41, 166.01, 170.93, 180.0,
    ];
    for (tick, (&got, want)) in turned.iter().zip(probe).enumerate() {
        // The probe prints a hundredth of a degree, and the turn's closing step is tabled to a
        // twentieth of one.
        assert!(
            (around(got) - want).abs() < 0.05,
            "tick {}: turned {got} degrees, Dota's server turned {want}",
            tick + 1
        );
    }
}
