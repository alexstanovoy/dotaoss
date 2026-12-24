//! A Noxious Plague between two hosts: what it brings along, and what is left of it when one of
//! those it concerns goes. The expected numbers are Dota 7.42a's (build 7029).

use dotaoss_core::{ModFlags, ModifierKind, PeriodicStats, StatDelta, rules};
use dotaoss_proto::{
    AbilityId, Cheat, DamageKind, EffectId, EventKind, HeroId, Inflictor, Period, Target, Team,
};

use crate::game::CastCx;
use crate::game::systems::modifiers::ApplyCtx;
use crate::game::tests::support::HeroTestFixture;
use crate::game::{
    CastOrigin, Dispel, DispelPower, Entity, Event, Modifier, VenomancerState, wire_id,
};

const PLAGUE: EffectId = EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY;
const GALE: EffectId = EffectId::VENOMANCER_VENOMOUS_GALE;
const GALE_TICKS: u32 = 15 * rules::TICKS_PER_SECOND;

/// Venomancer's Plague on the foe, and another enemy 700 off him, seventeen ticks of its flight.
/// Nobody moves or attacks.
fn outbreak(origin: CastOrigin) -> (HeroTestFixture, Entity) {
    let mut f = HeroTestFixture::new(HeroId::VENOMANCER, 200);
    f.world.cheats = true;
    f.set_level_and_skills(f.hero, 18, [0, 0, 0, 3]);
    let next = f.spawn_seated(3, Team::Dire, HeroId::PUDGE, (200, 700));
    for unit in [f.foe, next] {
        let still = Modifier::new(ModifierKind::Stunned, None, None, Some(900));
        f.world.apply_modifier(ApplyCtx::fixed(unit), still);
    }
    let unarmed = ModifierKind::state(EffectId(1), ModFlags::DISARMED);
    let held = Modifier::from_delta(unarmed, None, None, None);
    f.world.modifiers.put_raw(f.hero, held);
    let foe = f.foe;
    infect(&mut f, foe, origin);
    (f, next)
}

/// Has `unit` catch the Plague from Venomancer himself.
fn infect(f: &mut HeroTestFixture, unit: Entity, origin: CastOrigin) {
    let (hero, aim) = (f.hero, Target::Unit(wire_id(unit)));
    let with = Inflictor::Ability(AbilityId::NOXIOUS_PLAGUE);
    f.world.within_cast_of(hero, with, origin, |world| {
        assert!(
            world
                .cast_noxious_plague(CastCx::at_level(hero, AbilityId::NOXIOUS_PLAGUE, 2, aim))
                .is_some()
        );
    });
    for _ in 0..60 {
        if !f.has_effect(unit, PLAGUE) {
            f.step(1);
        }
    }
    assert!(f.has_effect(unit, PLAGUE), "it never came over");
}

/// Lays a Venomous Gale on the foe that beats for 20 pure each second.
fn lay_gale(f: &mut HeroTestFixture, origin: CastOrigin) {
    let gale = ModifierKind::periodic(
        GALE,
        Period::SECOND,
        20,
        DamageKind::Pure,
        false,
        true,
        f.world.tick,
        PeriodicStats::of(StatDelta::ZERO),
        ModFlags::NONE,
    );
    let (hero, foe, ability) = (f.hero, f.foe, AbilityId::VENOMOUS_GALE);
    let with = Inflictor::Ability(ability);
    f.world.within_cast_of(hero, with, origin, |world| {
        world.apply_ability_mod(foe, gale, Some(hero), ability, Some(GALE_TICKS));
    });
}

/// What is left of the Gale on `unit`, of how much.
fn gale_on(f: &HeroTestFixture, unit: Entity) -> Option<(u32, u32)> {
    let worn = f.world.modifiers.get(unit)?;
    let gale = worn.active().find(|held| held.effect_id() == GALE)?;
    Some((gale.ticks_left.get()?, gale.ticks_total.get()?))
}

/// Steps until the Plague has left the foe by itself.
fn outlast_the_plague(f: &mut HeroTestFixture) {
    for _ in 0..5 * rules::TICKS_PER_SECOND {
        if f.world.venomancer.flights.is_empty() {
            f.step(1);
        }
    }
    assert_eq!(f.world.venomancer.flights.len(), 1, "it flies to the next");
}

fn told(events: &[Event], unit: Entity, ability: AbilityId) -> Vec<i32> {
    let with = Some(Inflictor::Ability(ability));
    let told = events.iter().filter_map(|event| match event.kind() {
        EventKind::Damaged {
            target,
            amount,
            inflictor,
            ..
        } if target == wire_id(unit) && inflictor == with => Some(amount),
        _ => None,
    });
    told.collect()
}

/// It flies with whoever it concerns: once they are gone nothing of it is left, and its missile
/// strikes nobody.
#[test]
fn a_flying_plague_goes_with_its_caster_its_target_or_its_missile() {
    type Leave = fn(&mut HeroTestFixture, Entity, Entity);
    let ways: [(&str, Leave); 5] = [
        ("its caster resets", |f, _, _| f.cheat(0, Cheat::ResetHero)),
        ("its caster despawns", |f, _, _| {
            f.world.despawn(f.hero);
        }),
        ("its target resets", |f, _, _| f.cheat(3, Cheat::ResetHero)),
        ("its target despawns", |f, next, _| {
            f.world.despawn(next);
        }),
        ("its missile despawns", |f, _, missile| {
            f.world.despawn(missile);
        }),
    ];
    for (way, leave) in ways {
        let (mut f, next) = outbreak(CastOrigin::Primary);
        f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
        f.step(5);
        assert_eq!(f.world.venomancer.flights.len(), 1, "{way}");
        let missile = f.world.venomancer.flights[0].missile;
        leave(&mut f, next, missile);
        assert!(f.world.venomancer.is_idle(), "{way}");
        // Nothing of it is hashed either.
        assert_eq!(*f.world.venomancer, VenomancerState::default(), "{way}");
        for _ in 0..30 {
            let events = f.world.step();
            let struck = told(&events, next, AbilityId::NOXIOUS_PLAGUE);
            assert!(struck.is_empty(), "{way}: {struck:?}");
        }
        assert!(!f.has_effect(next, PLAGUE), "{way}");
    }
}

/// Dota 7.42a (build 7029): a Venomous Gale with 11.13 s of its 15 left as the Plague leaves lands
/// with them, 13 ticks later over 550 units, and goes on fading by what is left of the 15.
#[test]
fn a_spreading_plague_brings_a_gale_as_it_was_when_it_left() {
    let echo = CastOrigin::Echo { potency_pct: 50 };
    for (gale, whole) in [(CastOrigin::Primary, GALE_TICKS), (echo, GALE_TICKS / 2)] {
        let (mut f, next) = outbreak(CastOrigin::Primary);
        lay_gale(&mut f, gale);
        assert_eq!(gale_on(&f, f.foe), Some((whole, whole)));
        outlast_the_plague(&mut f);
        let left = gale_on(&f, f.foe).expect("the host wears it still");
        assert!(left.0 < whole - 100, "it has been on for a while");
        assert_eq!(left.1, whole);
        let mut flown = 0;
        while !f.has_effect(next, PLAGUE) {
            assert_eq!(gale_on(&f, next), None, "{flown} ticks into the flight");
            f.step(1);
            flown += 1;
            assert!(flown < 30, "it never landed");
        }
        assert!(flown > 10);
        assert_eq!(gale_on(&f, next), Some(left), "{gale:?}");
    }
}

/// A Soulbind copies the Plague alone, which then spreads with the Gale of another cast.
#[test]
fn a_carried_gale_beats_at_the_strength_of_its_own_cast() {
    let bound = CastOrigin::Soulbound { bonus_pct: 50 };
    let echo = CastOrigin::Echo { potency_pct: 50 };
    for (plague, gale, beat) in [
        (CastOrigin::Primary, CastOrigin::Primary, 20),
        (bound, CastOrigin::Primary, 20),
        (CastOrigin::Primary, bound, 30),
        (CastOrigin::Primary, echo, 10),
    ] {
        let (mut f, next) = outbreak(plague);
        lay_gale(&mut f, gale);
        outlast_the_plague(&mut f);
        let mut beats = Vec::new();
        for _ in 0..90 {
            let events = f.world.step();
            beats.extend(told(&events, next, AbilityId::VENOMOUS_GALE));
        }
        assert_eq!(beats, [beat, beat], "{gale:?} with {plague:?}");
    }
}

/// Dota 7.42a (build 7029): a host in reach keeps the 3 s its own Plague has left, and takes the
/// Gale that comes with the other.
#[test]
fn a_host_keeps_its_plague_and_takes_what_another_brings() {
    let (mut f, next) = outbreak(CastOrigin::Primary);
    f.step(60);
    infect(&mut f, next, CastOrigin::Primary);
    lay_gale(&mut f, CastOrigin::Primary);
    let plague_on = |f: &HeroTestFixture| {
        let worn = f.world.modifiers.get(next).expect("the next victim");
        let plague = worn.active().find(|held| held.effect_id() == PLAGUE);
        plague.expect("a host").ticks_left.get().expect("timed")
    };
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Expired, |held| {
            held.effect_id() == EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS
        });
    let before = plague_on(&f);
    let mut flown = 0;
    while gale_on(&f, next).is_none() {
        f.step(1);
        flown += 1;
        assert!(flown < 30, "nothing landed");
    }
    assert!(flown > 10, "it came ahead of the missile");
    assert_eq!(plague_on(&f), before - flown);
}

#[test]
fn a_plague_that_finds_its_target_invulnerable_brings_nothing() {
    let (mut f, next) = outbreak(CastOrigin::Primary);
    lay_gale(&mut f, CastOrigin::Primary);
    outlast_the_plague(&mut f);
    let guarded = ModifierKind::state(EffectId(1), ModFlags::INVULNERABLE);
    let held = Modifier::from_delta(guarded, None, None, Some(300));
    f.world.modifiers.put_raw(next, held);
    f.world.refresh_stats();
    for _ in 0..30 {
        let events = f.world.step();
        assert!(told(&events, next, AbilityId::NOXIOUS_PLAGUE).is_empty());
    }
    assert!(!f.has_effect(next, PLAGUE));
    assert_eq!(gale_on(&f, next), None);
    assert!(f.world.venomancer.is_idle());
}
