//! The stats the view shows are the settled ones of the tick it shows.
//!
//! The view reads the stat table as the tick leaves it. Whatever a later phase of the tick moved
//! (a blow that lowered health, a unit that turned in a stream) would show in the next tick's
//! stats if the table were only settled at the start of a tick. Every test here watches its world
//! (`watch_view_stats`): a tick that ends with a stat differing from the one derived afresh from the
//! state it ended in panics.

use bota_proto::{AbilityId, Fixed, HeroId, Order, Target, Vec2};

use super::hero_harness::{HeroTestFixture, stats_of};
use crate::game::dirty_stats::watch_view_stats;
use crate::game::wire_id;

fn huskar_hit_by_pudge() -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::HUSKAR, 120);
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::BERSERKERS_BLOOD => 4,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, 12, &skills);
    f
}

#[test]
fn the_view_shows_huskars_berserkers_blood_of_the_health_a_blow_left_him_in_the_same_tick() {
    let mut f = huskar_hit_by_pudge();
    watch_view_stats();
    f.order(
        1,
        Order::Attack {
            target: Target::Unit(wire_id(f.hero)),
        },
    );
    f.step(120);
    let health = f.world.health.get(f.hero).expect("health").hp;
    let max_health = f.world.stats.get(f.hero).expect("stats").max_hp;
    assert!(
        health < max_health,
        "the blows landed: {health:?} of {max_health:?}"
    );
}

/// A spot of the first river stream the world's ground calls water, and the way the stream flows there.
fn stream_spot(world: &crate::game::World) -> (Vec2, Vec2) {
    world
        .map
        .water_streams
        .iter()
        .flat_map(|stream| stream.iter())
        .find_map(|node| {
            let flow = bota_core::stream_dir(world.map.water_streams, node.at, true)?;
            world.in_water(node.at).then_some((node.at, flow))
        })
        .expect("the map has a stream with water in it")
}

#[test]
fn the_view_shows_the_stream_speed_of_the_facing_a_hero_turned_to_in_the_same_tick() {
    let mut f = HeroTestFixture::new(HeroId::DROW_RANGER, 3000);
    let (spot, flow) = stream_spot(&f.world);
    f.world.transform.get_mut(f.hero).expect("transform").pos = spot;
    f.world.refresh_stats();
    watch_view_stats();
    // Walks against the flow, so he turns while he stands in the stream and his speed with him.
    let against = Vec2::from_ints(
        if flow.x.raw > 0 { -400 } else { 400 },
        if flow.y.raw > 0 { -400 } else { 400 },
    );
    f.order(
        0,
        Order::Move {
            target: Target::Pos(spot + against),
        },
    );
    f.step(40);
}

/// Drow stood in a stream, with the speed he walks at on dry ground, a cheat to take him out of it
/// and the spot and the flow it carries him with.
fn drow_in_a_stream() -> (HeroTestFixture, Vec2, Vec2, Fixed) {
    let mut f = HeroTestFixture::new(HeroId::DROW_RANGER, 3000);
    f.world.cheats = true;
    f.world.refresh_stats();
    let dry = stats_of(&f.world, f.hero).move_speed;
    let (spot, flow) = stream_spot(&f.world);
    f.world.transform.get_mut(f.hero).expect("transform").pos = spot;
    f.world.transform.get_mut(f.hero).expect("transform").facing =
        bota_core::facing_towards(spot, spot + flow);
    f.world.refresh_stats();
    (f, spot, flow, dry)
}

fn teleport_cheat(at: Vec2) -> Order {
    Order::Cheat {
        cheat: bota_proto::Cheat::Teleport { at },
    }
}

#[test]
fn the_view_shows_drows_dry_speed_in_the_tick_a_teleport_cheat_takes_him_out_of_a_stream() {
    let (mut f, _, _, dry) = drow_in_a_stream();
    let wet = stats_of(&f.world, f.hero).move_speed;
    assert!(
        wet > dry,
        "the stream carries him with its flow: {wet:?} against {dry:?}"
    );
    watch_view_stats();
    f.order(0, teleport_cheat(f.mid));
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        dry,
        "he stands on dry ground and walks at his own speed in the tick that took him there"
    );
}

#[test]
fn the_view_shows_drows_stream_speed_in_the_tick_a_teleport_cheat_puts_him_in_a_stream() {
    let (mut f, spot, _, dry) = drow_in_a_stream();
    let wet = stats_of(&f.world, f.hero).move_speed;
    f.world.transform.get_mut(f.hero).expect("transform").pos = f.mid;
    f.world.refresh_stats();
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        dry,
        "dry before the teleport"
    );
    watch_view_stats();
    f.order(0, teleport_cheat(spot));
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        wet,
        "he stands in the stream and rides its flow in the tick that put him there"
    );
}
