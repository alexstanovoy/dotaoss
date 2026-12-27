//! Applied stat changes: what each is worth and what it ignores.

use dotaoss_core::MELEE_CREEP;

use crate::game::CastCx;
use crate::game::{
    AppliedModifier, AppliedModifiers, AppliedOrigin, Entity, MAX_APPLIED_MODIFIERS_PER_UNIT,
    World, cooldown_after, cost_after,
};
use dotaoss_proto::{DamageKind, HeroId, ModifierSpec, SlotId, Team, Vec2};

use super::support::spec;

fn one_applied(spec: ModifierSpec, ticks: u32) -> AppliedModifiers {
    let mut applied = AppliedModifiers::default();
    applied.push(AppliedModifier {
        spec,
        ticks_left: Some(ticks),
        origin: AppliedOrigin::Setup,
    });
    applied
}

/// A full per-unit set, every setup source and the one cheat source.
fn full_applied(spec: ModifierSpec) -> AppliedModifiers {
    let mut applied = AppliedModifiers::default();
    for at in 0..MAX_APPLIED_MODIFIERS_PER_UNIT {
        applied.push(AppliedModifier {
            spec,
            ticks_left: None,
            origin: if at + 1 == MAX_APPLIED_MODIFIERS_PER_UNIT {
                AppliedOrigin::Cheat
            } else {
                AppliedOrigin::Setup
            },
        });
    }
    applied
}

/// Puts a spec on a unit and works its stats out again.
fn apply(world: &mut World, on: Entity, spec: ModifierSpec, ticks: u32) {
    world.applied.insert(on, one_applied(spec, ticks));
    world.settle();
}

/// A requiem line in flight at a creep, its source carrying double
/// amplification.
fn amplified_requiem(ticks: u32) -> (World, Entity, Entity) {
    let mut world = World::new(&crate::KITS);
    let caster = world.spawn_hero(
        Team::Radiant,
        Vec2::from_ints(5000, 5000),
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
    );
    let target = world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5300, 5000));
    world.settle();
    apply(&mut world, caster, spec(|s| s.magic_damage = 20_000), ticks);
    world.set_souls(caster, 1);
    assert!(
        world
            .cast_requiem(CastCx::at_level(
                caster,
                dotaoss_proto::AbilityId::REQUIEM,
                0,
                dotaoss_proto::Target::None
            ))
            .is_some()
    );
    let line = world
        .entities
        .iter()
        .find_map(|entity| world.requiem_line.get(entity))
        .expect("the line is in flight");
    assert_eq!(line.owner, caster);
    (world, caster, target)
}

/// Runs one released line to the creep and returns the health it took.
fn land_requiem(world: &mut World, target: Entity) -> i32 {
    let before = world.health.get(target).expect("standing").hp;
    for _ in 0..64 {
        world.step();
        let after = world.health.get(target).expect("survives").hp;
        if after < before {
            return (before - after).to_int();
        }
    }
    panic!("the line did not reach the creep inside its bounded flight")
}

#[test]
#[should_panic(expected = "a unit may carry at most 65 applied modifiers")]
fn a_unit_refuses_one_applied_entry_past_its_bound() {
    let mut applied = full_applied(ModifierSpec::NOMINAL);
    applied.push(AppliedModifier {
        spec: ModifierSpec::NOMINAL,
        ticks_left: None,
        origin: AppliedOrigin::Setup,
    });
}

#[test]
fn a_requiem_line_takes_the_amplification_its_source_has_as_it_lands() {
    let (mut world, caster, target) = amplified_requiem(100);
    apply(&mut world, caster, spec(|s| s.magic_damage = 15_000), 100);
    assert_eq!(
        land_requiem(&mut world, target),
        120, // nevermore_requiem rank 1: 80 magical, half again
    );
}

#[test]
fn a_requiem_line_is_not_amplified_once_its_source_is_removed_and_the_slot_reused() {
    let (mut world, caster, target) = amplified_requiem(100);
    world.push_hit(None, caster, 1_000_000, DamageKind::Pure, None);
    world.step();
    assert!(!world.alive(caster));
    // Near enough for its side to see the creep the line is flying at.
    let replacement = world.spawn_unit(&MELEE_CREEP, Team::Radiant, Vec2::from_ints(5000, 4700));
    assert_eq!(
        replacement.index(),
        caster.index(),
        "the free slot is reused"
    );
    assert_ne!(replacement.generation(), caster.generation());
    apply(
        &mut world,
        replacement,
        spec(|s| s.magic_damage = 20_000),
        100,
    );
    assert_eq!(
        land_requiem(&mut world, target),
        80, // nevermore_requiem rank 1: neither body's amplification reaches it
    );
}

#[test]
fn rate_scales_floor_only_after_the_rate_is_applied() {
    assert_eq!(
        cooldown_after(1, ModifierSpec::MIN_SCALE),
        1,
        "a cooldown that was set keeps a tick"
    );
    assert_eq!(
        cooldown_after(0, ModifierSpec::MAX_SCALE),
        0,
        "no cooldown stays none"
    );
    assert_eq!(cooldown_after(100, ModifierSpec::MIN_SCALE), 25);
    assert_eq!(
        cost_after(1, ModifierSpec::MIN_SCALE),
        0,
        "a cost may reach nothing"
    );
    assert_eq!(cost_after(100, 0), 0, "a zero rate is nothing");
}
