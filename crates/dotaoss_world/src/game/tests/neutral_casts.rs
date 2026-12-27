//! Internal RNG tie-break, Spell::Uncast exhaustiveness, and cast-wait timing tests for neutral spells.

use dotaoss_core::{NeutralAbility, NeutralKind, Spell, ticks_of_ms};
use dotaoss_proto::{DamageKind, EventKind, Fixed, Target, Vec2};

use crate::game::{Entity, MatchRng, Purpose, UnitOrder, World, wire_id};

use super::support::*;

const CAMP: Vec2 = Vec2::from_ints(5000, 5000);

/// A world in daylight where heroes never die.
fn day() -> World {
    let mut world = World::new(&crate::KITS);
    world.tick = world.schedule().horn;
    world.immortal_heroes = true;
    world.creeps_halted = true;
    world
}

/// A Radiant hero that stays where it stands and strikes at nothing.
fn bystander(world: &mut World, at: Vec2) -> Entity {
    let hero = hero_at(world, at);
    world.set_order(hero, UnitOrder::Stand);
    hero
}

/// Wakes a camp onto a hero, with the blow of a hero that stands by.
fn rouse(world: &mut World, beast: Entity, by: Entity) {
    world.push_hit(Some(by), beast, 1, DamageKind::Physical, None);
    world.step();
}

/// Sets a unit's health to a share of its maximum.
fn set_health_pct(world: &mut World, unit: Entity, pct: i32) {
    let most = world.stats.get(unit).expect("derived").max_hp.to_int();
    world.health.get_mut(unit).expect("alive").hp = Fixed::from_int(most * pct / 100);
}

/// Steps until the unit casts the ability, at most `ticks` ticks. The world
/// is left in the tick of the cast.
fn until_cast(world: &mut World, caster: Entity, ability: NeutralAbility, ticks: u32) -> bool {
    for _ in 0..ticks {
        let events = world.step();
        let cast = events.iter().any(|event| {
            matches!(event.kind(), EventKind::AbilityCast { caster: who, ability: id, .. }
                if who == wire_id(caster) && id == ability.id())
        });
        if cast {
            return true;
        }
    }
    false
}

#[test]
fn satyr_mana_burn_breaks_an_equal_distance_tie_with_the_match_seed() {
    let mut winners = [false; 2];
    for stream in 0..16 {
        let mut world = day();
        world.rng = MatchRng::new(&[0; 32], stream);
        let satyr = world.spawn_neutral(NeutralKind::SatyrSoulstealer, CAMP, 1, 0);
        let candidates = [
            bystander(&mut world, CAMP + Vec2::from_ints(250, 0)),
            bystander(&mut world, CAMP + Vec2::from_ints(-250, 0)),
        ];
        let ai = world.neutral_ai.get_mut(satyr).expect("camp AI");
        ai.awake = true;
        ai.roused_by = Some(candidates[0]);
        world.settle();
        // Both heroes are within the KV range at equal distance. The match's
        // seeded tie order makes the same choice regardless of entity order.
        let expected =
            usize::from(world.tie_key(satyr, candidates[1]) < world.tie_key(satyr, candidates[0]));
        winners[expected] = true;
        world.tick_neutral_spells();
        assert_eq!(
            world.pending_cast(satyr).map(|cast| cast.target()),
            Some(Target::Unit(wire_id(candidates[expected])))
        );
        assert!(until_cast(&mut world, satyr, NeutralAbility::ManaBurn, 30));
    }
    assert_eq!(winners, [true, true]);
}

#[test]
fn the_spells_that_are_never_cast_stay_uncast() {
    let uncast: Vec<_> = dotaoss_core::NEUTRALS
        .iter()
        .flat_map(|def| def.abilities.iter())
        .filter(|a| matches!(a.spell(), Spell::Uncast))
        .collect();
    assert!(
        uncast.is_empty(),
        "all neutral abilities are now implemented rather than Spell::Uncast: {uncast:?}"
    );
}

/// Put the next roll in the requested range before letting the real AI take it.
fn stage_neutral_cast_roll(world: &mut World, range: std::ops::Range<u32>) {
    let stream = world.rng.global(Purpose::NeutralCast);
    for _ in 0..512 {
        if range.contains(&stream.clone().below(100)) {
            return;
        }
        stream.below(100);
    }
    panic!("required neutral cast roll was absent");
}

#[test]
fn a_neutral_that_lets_its_chance_pass_tries_again_exactly_eight_seconds_later() {
    let mut world = day();
    let ogre = world.spawn_neutral(NeutralKind::OgreMauler, CAMP, 1, 0);
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(150, 0));
    world.settle();
    set_health_pct(&mut world, ogre, 60);
    stage_neutral_cast_roll(&mut world, 25..100);
    rouse(&mut world, ogre, hero);

    let deadline = (0..30)
        .find_map(|_| {
            world.step();
            world.neutral_cast_wait.get(ogre).copied()
        })
        .expect("the staged miss starts a wait");
    assert_eq!(deadline, world.tick + ticks_of_ms(8000));
    stage_neutral_cast_roll(&mut world, 0..25);
    while world.tick + 1 < deadline {
        world.step();
        assert_eq!(world.neutral_cast_wait.get(ogre), Some(&deadline));
        assert!(world.pending_cast(ogre).is_none());
    }
    world.step();
    assert_eq!(world.tick, deadline);
    assert!(!world.neutral_cast_wait.contains(ogre));
    assert!(
        world.pending_cast(ogre).is_some()
            || matches!(
                world.action.get(ogre).map(|action| action.state),
                Some(crate::game::ActionState::CastAbility { .. })
            )
    );
}
