//! The Twin Gates at Dota 7.41f: a four-second warp at one gate carries its
//! caster out at the other gate's exit, for 30 mana given back if it is broken
//! off, with no cooldown, for either side and a courier alike; a stun or a
//! root breaks it, damage does not; both gates glow while it runs, seen only
//! by a side that sees them.

use dotaoss_core::{DOTA_TWIN_GATES, ModifierKind, WARP_CHANNEL_TICKS};
use dotaoss_proto::{
    EventKind, Fixed, HeroId, MapId, Order, Pick, SlotId, Target, Team, UnitKind, Vec2,
};

use crate::game::CastCx;
use crate::game::{Command, Entity, Event, UnitOrder, World, wire_id};

use super::support::*;

/// A match on the Dota map with its default objectives, a Shadow Fiend for
/// each side given, at the horn.
fn gates_match(sides: &[Team]) -> World {
    let mut cfg = config_on(MapId(0));
    cfg.rules.runes = dotaoss_proto::RuneSet::NONE;
    cfg.picks = sides
        .iter()
        .enumerate()
        .map(|(slot, team)| Pick {
            slot: SlotId::new(slot as u8).expect("slot fits"),
            team: *team,
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    world.clock_shift.game = dotaoss_proto::Ticks::new(world.schedule().horn);
    world
}

fn hero(world: &World, slot: usize) -> Entity {
    world.seats[slot].unit.expect("standing")
}

/// The Twin Gate standing at a spot.
fn gate(world: &World, index: usize) -> Entity {
    let at = DOTA_TWIN_GATES[index].at;
    world
        .entities
        .iter()
        .find(|&entity| {
            world.kind.get(entity) == Some(&UnitKind::TwinGate)
                && world.transform.get(entity).is_some_and(|t| t.pos == at)
        })
        .expect("the gate stands there")
}

fn pos(world: &World, unit: Entity) -> Vec2 {
    world.transform.get(unit).expect("standing").pos
}

/// Puts a unit in front of gate `index`, within its reach, standing still.
fn before_gate(world: &mut World, unit: Entity, index: usize) {
    let at = DOTA_TWIN_GATES[index].at + Vec2::from_ints(0, -170);
    world.transform.get_mut(unit).expect("standing").pos = at;
    world.set_order(unit, UnitOrder::Stand);
    world.settle();
}

/// A seat orders one of its units, validated as a client's order is, and
/// the world advances a tick.
fn order(
    world: &mut World,
    slot: usize,
    unit: Option<Entity>,
    order: Order,
    queue: dotaoss_proto::QueueMode,
) -> Vec<Event> {
    let slot = world.seats[slot].slot;
    let named = unit.map(wire_id);
    assert_eq!(world.validate_order(slot, named, &order), Ok(()));
    world.advance_trusted(&[Command::unit(slot, named, order, queue, 0).into()])
}

/// A click on a gate: an attack order at it.
fn click(at: Entity) -> Order {
    Order::Attack {
        target: dotaoss_proto::AttackTarget::Unit(wire_id(at)),
    }
}

fn mana(world: &World, unit: Entity) -> Fixed {
    world.mana.get(unit).expect("a pool").mana
}

/// Runs the world until a unit's warp has begun, at most a second.
fn until_channelling(world: &mut World, unit: Entity) {
    for _ in 0..30 {
        if world.is_channelling(unit) {
            return;
        }
        world.step();
    }
    assert!(world.is_channelling(unit), "the warp never began");
}

fn warped(events: &[Event]) -> Option<(dotaoss_proto::EntityId, dotaoss_proto::EntityId)> {
    events.iter().find_map(|event| match event.kind() {
        EventKind::GateWarped { from, to, .. } => Some((from, to)),
        _ => None,
    })
}

/// Runs the world until a warp lands, at most `limit` ticks; answers the
/// ticks it took and the landing's events.
fn until_warped(world: &mut World, limit: u32) -> Option<(u32, Vec<Event>)> {
    for ticks in 1..=limit {
        let events = world.step();
        if warped(&events).is_some() {
            return Some((ticks, events));
        }
    }
    None
}

fn glowing(world: &World, gate: Entity) -> bool {
    world.wears(gate, ModifierKind::TwinGateActive)
}

#[test]
fn a_warp_whose_exit_is_walled_off_lands_nowhere_and_gives_its_mana_back() {
    let mut world = gates_match(&[Team::Radiant]);
    stand_a_wall(
        &mut world,
        DOTA_TWIN_GATES[0].exit,
        dotaoss_core::rules::units(800),
    );
    let caster = hero(&world, 0);
    before_gate(&mut world, caster, 1);
    let (from, before) = (pos(&world, caster), mana(&world, caster));
    let at = gate(&world, 1);
    order(
        &mut world,
        0,
        None,
        click(at),
        dotaoss_proto::QueueMode::Now,
    );
    until_channelling(&mut world, caster);
    assert!(
        until_warped(&mut world, 2 * WARP_CHANNEL_TICKS).is_none(),
        "no landing is told"
    );
    assert!(!world.is_channelling(caster));
    assert_eq!(pos(&world, caster), from, "it stays where it channelled");
    assert!(
        mana(&world, caster) >= before,
        "the 30 mana given back: {:?} of {before:?}",
        mana(&world, caster)
    );
    assert!(!glowing(&world, gate(&world, 0)) && !glowing(&world, gate(&world, 1)));
}

#[test]
fn a_warp_shows_its_caster_to_the_gates_neutral_side_as_any_cast_at_a_unit_does() {
    let mut world = gates_match(&[Team::Radiant]);
    let caster = hero(&world, 0);
    before_gate(&mut world, caster, 1);
    let at = gate(&world, 1);
    order(
        &mut world,
        0,
        None,
        click(at),
        dotaoss_proto::QueueMode::Now,
    );
    until_channelling(&mut world, caster);
    assert!(
        world
            .exposure
            .get(caster)
            .is_some_and(|exposure| exposure.0[Team::Neutral as usize].is_some()),
        "the neutral side is shown the caster: its sight wakes the camps"
    );
}

#[test]
fn a_stunned_caster_begins_no_warp_by_any_path() {
    let mut world = gates_match(&[Team::Radiant]);
    let caster = hero(&world, 0);
    before_gate(&mut world, caster, 1);
    let at = gate(&world, 1);
    let slot = world
        .interaction_at(caster, wire_id(at))
        .expect("the warp's slot");
    put_on(&mut world, caster, ModifierKind::Stunned, 15);
    assert!(!world.begin_ability(caster, slot, Target::Unit(wire_id(at))));
    assert!(world.warp.get(caster).is_none());
}

#[test]
fn a_warp_begins_for_no_caster_that_has_fallen() {
    let mut world = gates_match(&[Team::Radiant, Team::Dire]);
    let caster = hero(&world, 0);
    before_gate(&mut world, caster, 1);
    let killer = hero(&world, 1);
    world.kill_by_hp_removal(killer, caster);
    let at = gate(&world, 1);
    assert!(
        world
            .warp_begins(CastCx::at_level(
                caster,
                dotaoss_proto::AbilityId::TWIN_GATE_WARP,
                0,
                Target::Unit(wire_id(at))
            ))
            .is_none()
    );
    assert!(world.warp.get(caster).is_none());
}

/// Stands a circle of closed ground on a world, beside everything else
/// standing on it.
fn stand_a_wall(
    world: &mut crate::game::World,
    at: dotaoss_proto::Vec2,
    radius: dotaoss_proto::Fixed,
) {
    let mut circles = world.clearance.circles().to_vec();
    circles.push((at, radius));
    world.clearance.set_circles(circles);
}
