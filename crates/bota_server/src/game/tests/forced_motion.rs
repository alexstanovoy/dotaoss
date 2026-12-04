//! Where forced motions and blinks end: each on the distance its data names, with nothing easing
//! the unit on the tick it arrives.

use bota_core::isqrt64;
use bota_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, SlotId, Target, Team, Vec2};

use super::hero_harness::{HeroTestFixture, give_item, grant_shard, step_ticks};
use crate::game::{Entity, PushPhase, UnitOrder, World};

/// A forced motion that has not ended after this many ticks is stuck.
const LONGEST_FORCED_MOTION: u32 = 120;

/// What the fixed-point arithmetic of a normalised direction may be off by, in raw units
/// (about 0.0002 of a world unit).
const ROUNDING_RAW: i64 = 16;

pub(super) fn distance_raw(from: Vec2, to: Vec2) -> i64 {
    isqrt64(from.distance_squared(to))
}

/// Asserts the straight line from `from` to `to` is `units` long, as the data says.
#[track_caller]
pub(super) fn assert_covered(from: Vec2, to: Vec2, units: i32, what: &str) {
    let one = i64::from(Fixed::ONE.raw);
    let covered = distance_raw(from, to);
    assert!(
        (covered - i64::from(units) * one).abs() <= ROUNDING_RAW,
        "{what}: covered {}.{:05}u from {from:?} to {to:?}, the data says {units}u",
        covered / one,
        covered % one * 100_000 / one
    );
}

/// Steps until `unit` is no longer in forced motion, and returns where its motion began and where
/// the unit stands on the tick the motion ended. An arc says where it began; a ground push does
/// not, so `stood_at` gives the spot of a unit that was standing still until it was pushed.
#[track_caller]
pub(super) fn run_forced_motion(
    world: &mut World,
    unit: Entity,
    stood_at: Option<Vec2>,
) -> (Vec2, Vec2) {
    let mut began = None;
    for _ in 0..LONGEST_FORCED_MOTION {
        step_ticks(world, 1);
        let moving = world.push.get(unit).copied();
        match (began, moving) {
            (None, Some(push)) => {
                began = Some(match push.phase {
                    PushPhase::Arc { from, .. } => from,
                    _ => stood_at.expect("a ground push begins where its unit stood"),
                });
            }
            (Some(from), None) if !world.horizontal_push.contains(unit) => {
                return (from, world.pos(unit).expect("the pushed unit stands"));
            }
            _ => {}
        }
    }
    panic!("the unit never began and ended an arc within {LONGEST_FORCED_MOTION} ticks");
}

fn learn(f: &mut HeroTestFixture, hero_level: u8, ranks: &[(Ab, u8)]) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .expect("book")
        .slots
        .iter()
        .map(|slot| {
            ranks
                .iter()
                .find(|(id, _)| *id == slot.id)
                .map_or(slot.level, |(_, rank)| *rank)
        })
        .collect();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, unit: Entity, id: Ab) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|book| book.slots.iter().position(|slot| slot.id == id))
        .expect("ability slot") as u8
}

#[test]
fn tidal_wave_shard_pushes_a_standing_foe_600_by_the_end_of_its_motion() {
    // `knockback_distance` 600. The foe stands still, so nothing but the wave moves it.
    let mut f = HeroTestFixture::new(HeroId::KUNKKA, 400);
    learn(&mut f, 7, &[(Ab::TIDAL_WAVE, 1)]);
    grant_shard(&mut f.world, f.hero);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.step(1);
    let stood_at = f.pos(f.foe);
    let slot = slot_of(&f.world, f.hero, Ab::TIDAL_WAVE);
    f.cast(0, slot, Target::Pos(stood_at));
    let (from, to) = run_forced_motion(&mut f.world, f.foe, Some(stood_at));
    assert_covered(from, to, 600, "Tidal Wave shard knockback");
}

#[test]
fn time_walk_level_one_aimed_400_away_lands_there_on_the_tick_the_dash_ends() {
    let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 1500);
    learn(&mut f, 1, &[(Ab::TIME_WALK, 1)]);
    let start = f.pos(f.hero);
    let slot = slot_of(&f.world, f.hero, Ab::TIME_WALK);
    f.cast(0, slot, Target::Pos(start + Vec2::from_ints(400, 0)));
    let mut dashing = false;
    for _ in 0..60 {
        f.step(1);
        let now = !f.world.faceless_void.dashes.is_empty();
        if dashing && !now {
            break;
        }
        dashing |= now;
    }
    assert!(dashing, "Time Walk must dash");
    assert!(f.world.faceless_void.dashes.is_empty(), "the dash ends");
    assert_covered(start, f.pos(f.hero), 400, "Time Walk level 1");
}

#[test]
fn waning_rift_with_an_aether_lens_lands_on_a_point_500_away_on_the_tick_it_blinks() {
    // `max_distance` 350 with 225 of cast range from the lens reaches the 500 aimed at.
    let mut f = HeroTestFixture::new(HeroId::PUCK, 1500);
    learn(&mut f, 10, &[(Ab::WANING_RIFT, 4)]);
    give_item(
        &mut f.world,
        f.hero,
        SlotId(0),
        bota_core::item_by_key("item_aether_lens").expect("Aether Lens"),
    );
    f.world.refresh_stats();
    f.step(1);
    let start = f.pos(f.hero);
    let slot = slot_of(&f.world, f.hero, Ab::WANING_RIFT);
    f.cast(0, slot, Target::Pos(start + Vec2::from_ints(500, 0)));
    for _ in 0..30 {
        f.step(1);
        if f.pos(f.hero) != start {
            break;
        }
    }
    assert_covered(start, f.pos(f.hero), 500, "Waning Rift with Aether Lens");
}

/// The unit of `unit` the side `viewer` is told, if it is told of it at all.
fn told_of(world: &World, viewer: Team, unit: Entity) -> Option<bota_proto::UnitView> {
    let id = crate::game::wire_id(unit);
    world
        .view(viewer)
        .units
        .into_iter()
        .find(|seen| seen.id == id)
}

#[test]
fn a_force_staff_push_shows_in_the_view_while_it_moves_and_not_once_it_has_landed() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_FIEND, 1500);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::FORCE_STAFF);
    f.world.refresh_stats();
    assert!(told_of(&f.world, Team::Radiant, f.hero).is_some_and(|unit| unit.forced.is_none()));
    assert!(f.world.use_item(
        f.hero,
        0,
        Target::Unit(crate::game::wire_id(f.hero)),
        &mut Vec::new()
    ));
    f.step(3);
    assert!(f.world.push.contains(f.hero), "the push is under way");
    let moving = told_of(&f.world, Team::Radiant, f.hero).expect("the hero is seen");
    assert!(
        moving.forced.is_some(),
        "a unit Force Staff is moving must show forced motion in the view"
    );
    let (_, _) = run_forced_motion(&mut f.world, f.hero, None);
    let landed = told_of(&f.world, Team::Radiant, f.hero).expect("the hero is seen");
    assert_eq!(landed.forced, None, "a landed unit shows no forced motion");
}

#[test]
fn a_side_that_cannot_see_a_pushed_unit_is_told_nothing_of_its_forced_motion() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_FIEND, 3000);
    f.world.all_vision = false;
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::FORCE_STAFF);
    f.world.refresh_stats();
    assert!(f.world.use_item(
        f.hero,
        0,
        Target::Unit(crate::game::wire_id(f.hero)),
        &mut Vec::new()
    ));
    f.step(3);
    f.world.refresh_sight();
    assert!(f.world.push.contains(f.hero), "the push is under way");
    assert!(
        told_of(&f.world, Team::Radiant, f.hero).is_some_and(|unit| unit.forced.is_some()),
        "its own side sees the push"
    );
    assert!(
        told_of(&f.world, Team::Dire, f.hero).is_none(),
        "a side that cannot see the hero is told nothing of it, and so nothing of its push"
    );
}

#[test]
fn force_staff_across_an_earthshaker_fissure_covers_its_600_and_not_a_unit_more() {
    // `push_length` 600. The Fissure stands across the push, as the real server crosses it.
    let mut f = HeroTestFixture::with_foe(HeroId::EARTHSHAKER, HeroId::AXE, 1500);
    learn(&mut f, 6, &[(Ab::FISSURE, 1)]);
    let axe = f.foe;
    f.world.set_order(axe, UnitOrder::Stand);
    f.step(1);
    let start = f.pos(axe);
    f.world.transform.get_mut(f.hero).expect("hero").pos = start + Vec2::from_ints(290, -450);
    f.step(1);
    let slot = slot_of(&f.world, f.hero, Ab::FISSURE);
    f.cast(0, slot, Target::Pos(start + Vec2::from_ints(290, 450)));
    f.step(30);
    give_item(&mut f.world, axe, SlotId(1), ItemId::FORCE_STAFF);
    f.world.transform.get_mut(axe).expect("axe").facing = bota_proto::Angle { brads: 0 };
    f.use_item_on(1, 0, axe);
    let (from, to) = run_forced_motion(&mut f.world, axe, None);
    assert_covered(from, to, 600, "Force Staff across a Fissure");
}
