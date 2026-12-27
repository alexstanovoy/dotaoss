//! The stats the view shows are the settled ones of the tick it shows.
//!
//! The view reads the stat table as the tick leaves it. Whatever a later phase of the tick moved
//! (a blow that lowered health, a unit that turned in a stream) would show in the next tick's
//! stats if the table were only settled at the start of a tick. Every test here watches its world
//! (`watch_view_stats`): a tick that ends with a stat differing from the one derived afresh from the
//! state it ended in panics.

use dotaoss_proto::{AbilityId, Fixed, HeroId, Order, Target, Vec2};

use super::support::{HeroTestFixture, stats_of};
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
            target: dotaoss_proto::AttackTarget::Unit(wire_id(f.hero)),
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
            let flow = dotaoss_core::stream_dir(world.map.water_streams, node.at, true)?;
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
            target: dotaoss_proto::NavTarget::Pos(spot + against),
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
        dotaoss_core::facing_towards(spot, spot + flow);
    f.world.refresh_stats();
    (f, spot, flow, dry)
}

fn teleport_cheat(at: Vec2) -> dotaoss_proto::Cheat {
    dotaoss_proto::Cheat::Teleport { at }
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
    f.cheat(0, teleport_cheat(f.mid));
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
    f.cheat(0, teleport_cheat(spot));
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        wet,
        "he stands in the stream and rides its flow in the tick that put him there"
    );
}

/// What the view shows of a regeneration, per second, as `(health, mana)`.
fn shown_regeneration(world: &crate::game::World, hero: crate::game::Entity) -> (Fixed, Fixed) {
    world
        .view(dotaoss_proto::Team::Radiant)
        .unit(wire_id(hero))
        .map(|unit| (unit.hp_regen, unit.mana_regen))
        .expect("the hero is shown")
}

/// Zeus on the big map, his match's first ticks played out in his fountain, with cheats on.
fn zeus_in_his_fountain() -> (crate::game::World, crate::game::Entity) {
    let mut config = super::support::config_on(dotaoss_proto::MapId(0));
    config.cheats = true;
    config.picks[0].hero = HeroId::ZEUS;
    let mut world = crate::game::World::for_match(&crate::KITS, &config, config.rng());
    let hero = world.seats[0].unit.expect("Zeus is stood up");
    world.cheats = true;
    super::support::run(&mut world, 30);
    (world, hero)
}

/// Compares what the view shows with what Dota's floats gave, in thousandths: ours is the per-tick
/// fixed-point regeneration, a second's worth of which lies within a hundredth of Dota's.
fn assert_shown_within_a_hundredth(shown: (Fixed, Fixed), dota: (i32, i32), why: &str) {
    let hundredth = Fixed::from_ratio(1, 100);
    for (ours, theirs) in [(shown.0, dota.0), (shown.1, dota.1)] {
        let gap = ours - Fixed::from_ratio(theirs, 1000);
        assert!(
            gap.raw.abs() < hundredth.raw,
            "{why}: {shown:?} against Dota's {dota:?} thousandths"
        );
    }
}

/// Dota 7.42a (real server, `GetHealthRegen` and `GetManaRegen` of Zeus in his fountain): 33.350 /
/// 22.210 at level 1, 44.400 / 34.555 at level 6 in the tick `HeroLevelUp` ran five times. The
/// reference harness's hero never stood in the fountain, which is why its HUD read +3.4 / +2.0.
#[test]
fn the_view_shows_zeus_fountain_regeneration_of_the_levels_the_cheat_gave_him_in_the_same_tick() {
    let (mut world, hero) = zeus_in_his_fountain();
    watch_view_stats();
    assert_shown_within_a_hundredth(
        shown_regeneration(&world, hero),
        (33_350, 22_210),
        "level 1 in the fountain",
    );
    super::support::cheat_for(&mut world, 0, dotaoss_proto::Cheat::Levels { count: 5 });
    assert_shown_within_a_hundredth(
        shown_regeneration(&world, hero),
        (44_400, 34_555),
        "level 6 in the tick the cheat gave the levels",
    );
}

/// Dota 7.42a: the fountain's buff stays on a hero moved out of the fountain as long as a modifier
/// of three seconds put on in the same tick (the same tick or one later: 121 or 122 against 121),
/// and the regeneration it gives goes with it, back to 3.400 / 1.975 at level 6.
#[test]
fn the_view_keeps_the_fountains_regeneration_for_its_three_seconds_after_a_teleport_out_of_it() {
    let (mut world, hero) = zeus_in_his_fountain();
    watch_view_stats();
    let command = |cheat| {
        crate::game::Command::cheat(dotaoss_proto::SlotId::of::<0>(), None, cheat, 0).into()
    };
    let [radiant, dire] = world.map.fountains;
    let away = Vec2::from_ints(
        (radiant.x.to_int() + dire.x.to_int()) / 2,
        (radiant.y.to_int() + dire.y.to_int()) / 2,
    );
    world.advance_trusted(&[
        command(dotaoss_proto::Cheat::Levels { count: 5 }),
        command(dotaoss_proto::Cheat::Stun {
            target: Target::None,
            ticks: dotaoss_proto::ModifierTicks::of::<{ 3 * dotaoss_core::rules::TICKS_PER_SECOND }>(),
        }),
        command(dotaoss_proto::Cheat::Teleport { at: away }),
    ]);
    assert!(world.refused.is_empty(), "refused: {:?}", world.refused);
    let stunned = |world: &crate::game::World| {
        world.modifiers.get(hero).is_some_and(|held| {
            held.active()
                .any(|modifier| matches!(modifier.kind, dotaoss_core::ModifierKind::Stunned))
        })
    };
    let mut stun_ended = None;
    let mut fountain_ended = None;
    for tick in 0..120 {
        let (health, _) = shown_regeneration(&world, hero);
        if stun_ended.is_none() && !stunned(&world) {
            stun_ended = Some(tick);
        }
        if fountain_ended.is_none() && health < Fixed::from_int(10) {
            fountain_ended = Some(tick);
        }
        world.step();
    }
    let (stun_ended, fountain_ended) = (
        stun_ended.expect("the stun of three seconds ended"),
        fountain_ended.expect("the fountain's regeneration ended"),
    );
    assert!(
        (stun_ended..=stun_ended + 1).contains(&fountain_ended),
        "the fountain's regeneration ended in tick {fountain_ended} after the stun of three seconds in tick {stun_ended}"
    );
    assert_shown_within_a_hundredth(
        shown_regeneration(&world, hero),
        (3_400, 1_975),
        "level 6 out of the fountain",
    );
}

/// A Dismember phases what it pulls, and only while it pulls it: the pull ends in the middle of the
/// hold, in a tick that changes nothing else about its victim.
#[test]
fn the_view_shows_a_creep_no_longer_phased_in_the_tick_a_dismember_stops_pulling_it() {
    let mut f = HeroTestFixture::new(HeroId::PUDGE, 3000);
    f.set_level_and_skills(f.hero, 12, [4, 1, 4, 2]);
    let creep = f.world.spawn_unit(
        &dotaoss_core::MELEE_CREEP,
        dotaoss_proto::Team::Dire,
        f.mid + Vec2::from_ints(130, 0),
    );
    f.world.refresh_stats();
    watch_view_stats();
    f.cast_hero_projected(AbilityId::DISMEMBER, Target::Unit(wire_id(creep)));
    let pulling = |f: &HeroTestFixture| {
        f.world.modifiers.get(creep).and_then(|held| {
            held.active().find_map(|modifier| match modifier.kind {
                dotaoss_core::ModifierKind::Dismembered { pulling, .. } => Some(pulling),
                _ => None,
            })
        })
    };
    let mut phases = Vec::new();
    for _ in 0..60 {
        f.step(1);
        if let Some(pulling) = pulling(&f) {
            let phased = stats_of(&f.world, creep).phased;
            assert_eq!(phased, pulling, "after {phases:?}");
            phases.push(phased);
        }
    }
    phases.dedup();
    assert_eq!(phases, [true, false], "pulled first, then held where it is");
}
