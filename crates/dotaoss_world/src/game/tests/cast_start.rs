//! Cast start: a caster that has to turn to its aim begins the cast while still coming round.
//!
//! Dota's server settles once, the first tick the cast is in reach, how far off its aim the
//! caster may still be and begin: the further round it was ordered, and the faster it turns, the
//! further off. The cast begins on the first tick that starts within that. The ticks below are
//! Dota's own, from a probe that orders one cast at a point `degrees` round from the caster's
//! facing and reads the tick its cast begins (a Blink Dagger moves the hero, a Meat Hook's cast
//! point opens); the held gaps are from a second probe that sets the caster's facing to `held`
//! degrees short of the point every tick and bisects `held` to the one the cast still begins at
//! (Dota 7.42a build 6997).
#![expect(
    clippy::float_arithmetic,
    reason = "the probe's angles are measured in degrees, to a hundredth"
)]

use dotaoss_core::facing_towards;
use dotaoss_proto::{Angle, HeroId, ItemId, ItemSlot, Order, Target, Vec2};

use super::support::*;
use crate::game::{Entity, World};

const START: Vec2 = Vec2::from_ints(6000, 6000);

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
        slot: ItemSlot::of::<0>(),
        target: Target::Pos(spot),
    }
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
