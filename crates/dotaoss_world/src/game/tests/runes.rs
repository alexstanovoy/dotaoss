//! Runes at Dota 7.41f on the Dota map: when and where they appear, who takes
//! them, and what each does to the hero that takes it.
//!
//! Every test plays a match from its setup through the world's own orders
//! and ticks, and reads what a side's view tells. The game clock is moved
//! to the minute a test needs with [`step_at`].

use dotaoss_core::{ModifierKind, map_of, rules};
use dotaoss_proto::{
    EffectId, EventKind, HeroId, MapId, ObjectiveSet, Order, Pick, RuneKind, RuneSet, SlotId,
    Target, Team, Vec2,
};

use crate::game::{Entity, Event, UnitOrder, World, wire_id};

use super::support::*;

/// A match on the Dota map with every rune it plays and no other objective,
/// its seats Shadow Fiends of the sides given, before any tick.
fn rune_match(sides: &[Team]) -> World {
    let cfg = rune_config(sides);
    World::for_match(&cfg, cfg.rng())
}

/// The setup of [`rune_match`].
pub(super) fn rune_config(sides: &[Team]) -> crate::game::MatchConfig {
    let mut cfg = config_on(MapId(0));
    cfg.rules.runes = RuneSet::ALL;
    cfg.rules.objectives = ObjectiveSet::NONE;
    cfg.picks = sides
        .iter()
        .enumerate()
        .map(|(slot, team)| Pick {
            slot: SlotId(slot as u8),
            team: *team,
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    cfg
}

/// Steps the one tick whose game clock is `clock`, whatever came before it.
/// [`step_at`] the game clock's minute `minute` of the world's match, `off` ticks from it.
pub(super) fn step_at_minute(world: &mut World, minute: u32, off: i32) -> Vec<Event> {
    let clock = world
        .schedule()
        .at_minute(minute)
        .saturating_add_signed(off);
    step_at(world, clock)
}

pub(super) fn step_at(world: &mut World, clock: u32) -> Vec<Event> {
    world.tick = clock - 1 - world.clock_shift.game.count();
    world.step()
}

/// The runes lying anywhere, as the view of everything tells.
pub(super) fn lying(world: &World) -> Vec<dotaoss_proto::RuneView> {
    world.view_full().runes
}

/// The hero of a seat.
pub(super) fn hero(world: &World, slot: usize) -> Entity {
    world.seats[slot].unit.expect("standing")
}

/// Puts a hero at a spot, standing still.
pub(super) fn place(world: &mut World, unit: Entity, at: Vec2) {
    world.transform.get_mut(unit).expect("standing").pos = at;
    world.set_order(unit, UnitOrder::Stand);
    world.settle();
}

/// The map's rune spots: the two river spots, then the Dire and the Radiant
/// jungle's.
fn spots() -> [Vec2; 4] {
    let spots = map_of(MapId(0)).rune_spots;
    std::array::from_fn(|at| spots[at].at)
}

const RIVER_TOP: usize = 0;
const RADIANT_JUNGLE: usize = 3;

#[test]
fn a_watcher_leaving_vision_on_the_spawn_tick_gets_no_hidden_rune_event() {
    let mut world = rune_match(&[Team::Radiant]);
    let viewer = hero(&world, 0);
    let at = spots()[RIVER_TOP];
    world.tick = world.schedule().at_minute(2) - 1;
    // Find the actual terrain's edge of sight rather than assuming an unobstructed circle.
    let mut last_seen = None;
    for distance in (300..2400).step_by(4) {
        let from = at + Vec2::from_ints(distance, 0);
        place(&mut world, viewer, from);
        if world.can_see_point(Team::Radiant, at) {
            last_seen = Some(from);
        } else if last_seen.is_some() {
            break;
        }
    }
    let from = last_seen.expect("an edge of the rune spot's vision");
    place(&mut world, viewer, from);
    assert!(world.can_see_point(Team::Radiant, at));
    let events = advance_validated(
        &mut world,
        None,
        Order::Move {
            target: Target::Pos(from + Vec2::from_ints(500, 0)),
        },
    );
    assert!(
        world.pos(viewer).unwrap().x > from.x,
        "the real move order took a step"
    );
    assert!(
        !world
            .view(Team::Radiant)
            .runes
            .iter()
            .any(|rune| rune.pos == at),
        "the post-movement snapshot hides this spawn"
    );
    let spawned_here =
        |event: &EventKind| matches!(event, EventKind::RuneSpawned { at: spot, .. } if *spot == at);
    assert!(
        crate::game::perspective::visible_events(&events, None)
            .iter()
            .any(spawned_here),
        "the rune really spawned on this tick"
    );
    assert!(
        !crate::game::perspective::visible_events(&events, Some(Team::Radiant))
            .iter()
            .any(spawned_here),
        "the event must use the snapshot's post-movement sight"
    );
}

/// Sends a hero to take the rune a view shows, as the order to take it does.
fn send_to_take(world: &mut World, taker: Entity, rune: &dotaoss_proto::RuneView) {
    assert!(world.take_item(taker, rune.id), "the hero may take it");
}

/// A match whose first seat's hero stands at the river spot with a rune of a
/// kind lying under it and the order to take it given, one tick before it is
/// taken. The hero takes nothing unasked: the order is what takes it.
fn rune_under_hero(sides: &[Team], kind: RuneKind) -> (World, Entity) {
    let mut world = rune_match(sides);
    let taker = hero(&world, 0);
    world.put_rune(kind, RIVER_TOP);
    place(&mut world, taker, spots()[RIVER_TOP]);
    let rune = lying(&world)[0];
    send_to_take(&mut world, taker, &rune);
    (world, taker)
}

/// A match whose first seat's hero has taken a rune of a kind.
fn took(sides: &[Team], kind: RuneKind) -> (World, Entity) {
    let (mut world, taker) = rune_under_hero(sides, kind);
    let events = world.step();
    assert!(
        events.iter().any(|event| matches!(
            event.kind(),
            EventKind::RuneActivated { kind: got, bottled: false, .. } if got == kind
        )),
        "the rune took effect on the tick the hero was ordered to take it standing on it"
    );
    assert!(lying(&world).is_empty(), "and is gone");
    (world, taker)
}

fn radiant_and_dire() -> [Team; 2] {
    [Team::Radiant, Team::Dire]
}

#[test]
fn each_river_runes_advertised_expiry_is_its_first_absent_tick() {
    let mut world = rune_match(&[Team::Radiant]);
    world.creeps_halted = true;
    step_at_minute(&mut world, 0, 0);
    for (minute, count) in [(2, 2), (4, 2), (6, 2), (8, 1), (10, 1)] {
        let runes: Vec<_> = lying(&world)
            .into_iter()
            .filter(|r| r.expires_at.is_some())
            .collect();
        assert_eq!(
            runes.len(),
            count,
            "all river runes advertise expiry before {minute}:00"
        );
        let expected = world.schedule().at_minute(minute);
        let mut first_absent = std::collections::BTreeMap::new();
        for rune in &runes {
            assert_eq!(rune.expires_at, Some(dotaoss_proto::Tick::new(expected)));
        }
        while world.clock() < expected {
            world.step();
            let present = lying(&world);
            for rune in &runes {
                if !present.iter().any(|r| r.id == rune.id) {
                    first_absent.entry(rune.id).or_insert(world.clock());
                }
            }
        }
        for rune in runes {
            assert_eq!(
                first_absent
                    .get(&rune.id)
                    .copied()
                    .map(dotaoss_proto::Tick::new),
                rune.expires_at,
                "the advertised deadline equals the first absence, not a later observation"
            );
        }
    }
}

#[test]
fn true_sight_and_a_revealing_effect_cannot_disclose_disguise() {
    for source in ["sentry", "tower", "gem"] {
        let (mut world, taker) = took(&radiant_and_dire(), RuneKind::Invisibility);
        run(&mut world, dotaoss_core::INVISIBILITY_FADE_TICKS + 1);
        let at = world.pos(taker).unwrap();
        let enemy = hero(&world, 1);
        let nearby = at + Vec2::from_ints(80, 0);
        match source {
            "sentry" => {
                place(&mut world, enemy, at + Vec2::from_ints(1100, 0));
                let eye = a_creep_at(&mut world, Team::Dire, nearby);
                world.set_order(eye, UnitOrder::Stand);
                world.spawn_unit(&dotaoss_core::SENTRY_WARD, Team::Dire, nearby);
            }
            "tower" => {
                world.spawn_unit(dotaoss_core::tower_def(1), Team::Dire, nearby);
            }
            "gem" => {
                place(&mut world, enemy, nearby);
            }
            _ => unreachable!(),
        }
        world.settle();
        // Stage a gem carrier's detection range. The item has no catalogue entry yet.
        let refresh = |world: &mut World| {
            if source == "gem" {
                world.stats.get_mut(enemy).unwrap().true_sight = rules::units(900);
            }
            world.refresh_sight();
        };
        refresh(&mut world);

        let mut ordinary = world.clone();
        ordinary
            .modifiers
            .get_mut(taker)
            .unwrap()
            .0
            .retain(|held| held.kind != ModifierKind::RuneDisguise);
        ordinary.ensure_stats(taker);
        refresh(&mut ordinary);
        assert!(
            ordinary.shows(Team::Dire, taker),
            "{source} sees the faded rune"
        );

        put_on(
            &mut world,
            taker,
            ModifierKind::Dismembered {
                level: 0,
                bites: 3,
                channel_ms: 1000,
                pulling: false,
            },
            90,
        );
        world.ensure_stats(taker);
        refresh(&mut world);
        let own = world.view(Team::Radiant);
        assert!(
            own.units
                .iter()
                .find(|unit| unit.id == wire_id(taker))
                .unwrap()
                .effects
                .iter()
                .any(|effect| effect.id == EffectId::RUNE_DISGUISE && effect.ticks_left.is_some())
        );
        assert!(
            !world.can_see(Team::Dire, taker),
            "{source}: scheduled visibility"
        );
        assert_no_disguise_in_enemy_view(&world, taker, false);
        // A displaced unit uses the immediate sight path rather than the stored row.
        world.transform.get_mut(taker).unwrap().pos = at + Vec2::from_ints(1, 0);
        assert!(
            !world.shows(Team::Dire, taker),
            "{source}: immediate visibility"
        );
        assert_no_disguise_in_enemy_view(&world, taker, false);

        // Force the wearer into sight with its effect still attached to check
        // the independent, own-side-only effect projection.
        let stats = world.stats.get_mut(taker).unwrap();
        stats.hides = false;
        stats.true_sight_immune = false;
        refresh(&mut world);
        assert_no_disguise_in_enemy_view(&world, taker, true);

        world.reveal_from_attack(taker, enemy);
        refresh(&mut world);
        assert_no_disguise_in_enemy_view(&world, taker, true);
    }
}

fn assert_no_disguise_in_enemy_view(world: &World, hero: Entity, visible: bool) {
    let view = world.view(Team::Dire);
    assert_eq!(
        view.units.iter().any(|unit| unit.id == wire_id(hero)),
        visible
    );
    assert!(
        !view
            .units
            .iter()
            .flat_map(|unit| &unit.effects)
            .any(|effect| effect.id == EffectId::RUNE_DISGUISE)
    );
}

/// The runes lying at one spawner, in the order they appeared (where no entity slot was reused).
fn lying_at_spot(world: &World, spot: usize) -> Vec<(dotaoss_proto::RuneView, Vec2)> {
    let mut runes = lying(world);
    runes.sort_by_key(|rune| (rune.id.index(), rune.id.generation()));
    runes
        .into_iter()
        .filter(|rune| {
            world
                .entities
                .iter()
                .find(|&entity| wire_id(entity) == rune.id)
                .and_then(|entity| world.rune.get(entity))
                .is_some_and(|held| usize::from(held.spot) == spot)
        })
        .map(|rune| (rune, rune.pos))
        .collect()
}

/// Whether `at` lies `units` from `origin`, give or take one unit of rounding.
fn about(origin: Vec2, at: Vec2, units: i32) -> bool {
    let d2 = origin.distance_squared(at);
    rules::units(units - 1).squared_raw() <= d2 && d2 <= rules::units(units + 1).squared_raw()
}

/// Whether every two of some positions lie at least the spawner's spacing apart.
fn spaced(positions: &[Vec2]) -> bool {
    let least = rules::units(dotaoss_core::RUNE_SPACING).squared_raw();
    positions.iter().enumerate().all(|(i, a)| {
        positions[i + 1..]
            .iter()
            .all(|b| a.distance_squared(*b) >= least)
    })
}

#[test]
fn accumulated_bounties_keep_to_the_spawner_cap_stand_clear_and_can_be_reached() {
    let mut world = rune_match(&radiant_and_dire());
    for spot in 0..spots().len() {
        for _ in 0..=dotaoss_proto::MAX_RUNES_AT_SPOT {
            world.put_rune(RuneKind::Bounty, spot);
            world.tick += 1;
        }
        let positions: Vec<Vec2> = lying_at_spot(&world, spot)
            .iter()
            .map(|(_, at)| *at)
            .collect();
        assert_eq!(
            positions.len(),
            dotaoss_proto::MAX_RUNES_AT_SPOT,
            "spawner {spot}: the cap is the wire's bound"
        );
        assert!(spaced(&positions), "spawner {spot}: {positions:?}");
        for at in positions {
            assert!(world.clearance.stands_clear(at), "spawner {spot}: {at:?}");
            let path = crate::game::find_path(
                &world.clearance,
                spots()[spot] + Vec2::from_ints(400, 0),
                at,
                rules::units(rules::HERO_COLLISION),
            );
            assert!(
                path.last().is_some_and(
                    |end| end.within(at, rules::units(dotaoss_core::RUNE_PICKUP_RANGE))
                ),
                "a hero can approach each bounty within pickup range: {at:?}"
            );
        }
    }
}

/// Not the reference: where nothing can stand, no rune is put (a rune nobody can come within
/// reach of would be lost).
#[test]
fn a_bounty_is_not_put_on_ground_nothing_can_stand_on() {
    let mut world = rune_match(&radiant_and_dire());
    let origin = spots()[RADIANT_JUNGLE];
    let mut circles = world.clearance.circles().to_vec();
    // Everything within 130 of the spawner, the first ring (90) and not the second (180).
    circles.push((origin, rules::units(130)));
    world.clearance.set_circles(circles);
    world.put_rune(RuneKind::Bounty, RADIANT_JUNGLE);
    world.put_rune(RuneKind::Bounty, RADIANT_JUNGLE);
    let stacked = lying_at_spot(&world, RADIANT_JUNGLE);
    assert_eq!(stacked.len(), 2);
    assert_eq!(
        stacked[0].1, origin,
        "the spawner's own spot is taken as it is"
    );
    assert!(
        about(origin, stacked[1].1, 180),
        "the second ring: {:?}",
        stacked[1].1
    );
    assert!(world.clearance.stands_clear(stacked[1].1));
}

fn a_creep_at(
    world: &mut crate::game::World,
    team: dotaoss_proto::Team,
    at: dotaoss_proto::Vec2,
) -> crate::game::Entity {
    let creep = world.spawn_unit(&dotaoss_core::MELEE_CREEP, team, at);
    world.settle();
    creep
}

fn advance_validated(
    world: &mut crate::game::World,
    unit: Option<crate::game::Entity>,
    order: dotaoss_proto::Order,
) -> Vec<crate::game::Event> {
    let command = crate::game::Command {
        slot: dotaoss_proto::SlotId(0),
        unit: unit.map(crate::game::wire_id),
        order,
        queue: false,
        seq: 0,
    };
    assert_eq!(
        world.validate_order(command.slot, command.unit, &command.order),
        Ok(())
    );
    let tick = world.tick;
    let events = world.advance_trusted(&[command]);
    assert_eq!(world.tick, tick + 1);
    events
}
