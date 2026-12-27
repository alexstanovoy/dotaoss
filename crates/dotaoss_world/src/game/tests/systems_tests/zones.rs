//! Zones that keep a debuff on whoever stands in them.

use std::num::NonZeroU32;

use dotaoss_core::{ModFlags, ModifierKind, PeriodicStats};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, HeroId, Period, Team};

use crate::game::tests::support::{HeroTestFixture, blows_on};
use crate::game::{Entity, GroundZone, Modifier, ZoneDef};

/// A burn whose row has it beat on impact and as it ends.
const AT_ONCE: EffectId = EffectId::BATTLE_HUNGER;
/// A burn whose row has it beat after each interval.
const AFTER_INTERVAL: EffectId = EffectId::FIREBALL_BURN;
const LINGER: NonZeroU32 = NonZeroU32::new(20).unwrap();

/// Two heroes who stand still 200 apart.
fn standing() -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::LION, 200);
    for unit in [f.hero, f.foe] {
        let still = Modifier::new(ModifierKind::Stunned, None, None, Some(1_000));
        f.world.put_modifier(unit, still);
    }
    f
}

/// Keeps a burn of 10 pure damage each half second on the enemies of `owner` about its foe.
fn keep_burn(f: &mut HeroTestFixture, owner: Entity, team: Team, effect: EffectId, ticks: u32) {
    let debuff = ModifierKind::periodic(
        effect,
        Period::of_ticks::<15>(),
        10,
        DamageKind::Pure,
        false,
        true,
        0,
        PeriodicStats::ZERO,
        ModFlags::NONE,
    );
    let center = f.pos(f.foe);
    let zone = GroundZone {
        affect_enemies: true,
        ..GroundZone::new(owner, team, AbilityId::FIREBALL, center, 150, ticks)
    };
    f.world.spawn_ground_zone(zone.keeping(ZoneDef {
        debuff,
        linger: LINGER,
    }));
}

/// The ticks, of the next `ticks`, on which the foe is burned, once for each blow.
fn burned(f: &mut HeroTestFixture, ticks: u32) -> Vec<u32> {
    let foe = f.foe;
    let mut beaten = Vec::new();
    for tick in 0..ticks {
        let events = f.world.step();
        let blows = blows_on(&events, foe, DamageKind::Pure);
        assert!(blows.iter().all(|&blow| blow == 10), "{blows:?}");
        beaten.extend(blows.iter().map(|_| tick));
    }
    beaten
}

fn gaps(beaten: &[u32]) -> Vec<u32> {
    beaten.windows(2).map(|pair| pair[1] - pair[0]).collect()
}

#[test]
fn a_kept_burn_beats_from_the_tick_its_wearer_steps_in() {
    let mut f = standing();
    let (hero, home) = (f.hero, f.pos(f.foe));
    keep_burn(&mut f, hero, Team::Radiant, AT_ONCE, 200);
    let away = f.pos(hero);
    f.world.transform.get_mut(f.foe).expect("it stands").pos = away;
    assert!(burned(&mut f, 7).is_empty());
    f.world.transform.get_mut(f.foe).expect("it stands").pos = home;
    let beaten = burned(&mut f, 40);
    assert!(beaten[0] <= 1, "{beaten:?}");
    assert_eq!(gaps(&beaten), [15, 15]);
}

#[test]
fn zones_that_overlap_burn_once_a_beat() {
    let mut f = standing();
    let hero = f.hero;
    keep_burn(&mut f, hero, Team::Radiant, AT_ONCE, 90);
    keep_burn(&mut f, hero, Team::Radiant, AT_ONCE, 90);
    let beaten = burned(&mut f, 60);
    assert_eq!(gaps(&beaten), [15, 15, 15]);
}

#[test]
fn zones_of_two_casters_that_overlap_keep_one_beat() {
    let mut f = standing();
    let (hero, at) = (f.hero, (0, 400));
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, at);
    keep_burn(&mut f, hero, Team::Radiant, AFTER_INTERVAL, 90);
    keep_burn(&mut f, ally, Team::Radiant, AFTER_INTERVAL, 90);
    let beaten = burned(&mut f, 70);
    assert_eq!(gaps(&beaten), [15, 15, 15]);
}

#[test]
fn a_zone_laid_over_another_moves_no_beat() {
    let mut f = standing();
    let hero = f.hero;
    keep_burn(&mut f, hero, Team::Radiant, AT_ONCE, 90);
    let first = burned(&mut f, 20);
    keep_burn(&mut f, hero, Team::Radiant, AT_ONCE, 90);
    let second = burned(&mut f, 45);
    assert_eq!(gaps(&first), [15]);
    assert_eq!(second[0] + 20 - first[1], 15);
    assert_eq!(gaps(&second), [15, 15]);
}

#[test]
fn a_kept_burn_goes_on_through_its_linger() {
    let mut f = standing();
    let hero = f.hero;
    keep_burn(&mut f, hero, Team::Radiant, AFTER_INTERVAL, 32);
    // Laid for the last time 31 ticks after the first, it holds to the 51st: beats at 15, 30, 45.
    let beaten = burned(&mut f, 100);
    assert_eq!(beaten.len(), 3, "{beaten:?}");
    assert_eq!(gaps(&beaten), [15, 15]);
    assert!(!f.has_effect(f.foe, AFTER_INTERVAL));
}

#[test]
fn a_zone_without_a_period_never_pulses() {
    let mut f = standing();
    let zone = GroundZone {
        period: None,
        damage: 10,
        damage_kind: DamageKind::Pure,
        affect_enemies: true,
        ..GroundZone::new(
            f.hero,
            Team::Radiant,
            AbilityId::FIREBALL,
            f.pos(f.foe),
            150,
            60,
        )
    };
    f.world.spawn_ground_zone(zone);
    assert!(burned(&mut f, 61).is_empty());
    assert!(f.world.owned_effects.records.ground_zones.is_empty());
}

/// How long the effect on the foe still holds.
fn left_of(f: &HeroTestFixture, effect: EffectId) -> Option<u32> {
    let mut worn = f.world.modifiers.get(f.foe)?.active();
    worn.find(|held| held.effect_id() == effect)?
        .ticks_left
        .get()
}

/// Lays another debuff on the foe: what lands on it from then on is worn after that one, and what
/// is only renewed keeps its place before it.
fn lay_a_later_debuff(f: &mut HeroTestFixture) {
    let later = Modifier::new(ModifierKind::Disarmed, None, None, Some(1_000));
    f.world.put_modifier(f.foe, later);
}

/// What the foe wears, in the order it landed.
fn worn(f: &HeroTestFixture) -> Vec<(EffectId, Option<Entity>)> {
    let held = f.world.modifiers.get(f.foe).expect("it stands");
    held.active()
        .map(|held| (held.effect_id(), held.source))
        .collect()
}

#[test]
fn a_kept_burn_lands_once_on_who_steps_in_and_is_only_renewed_from_then_on() {
    for effect in [AFTER_INTERVAL, AT_ONCE] {
        let mut f = standing();
        let hero = f.hero;
        keep_burn(&mut f, hero, Team::Radiant, effect, 90);
        f.step(2);
        let burning = left_of(&f, effect).expect("the burn landed");
        lay_a_later_debuff(&mut f);
        let landed = worn(&f);
        for _ in 1..=10 {
            f.step(1);
            assert_eq!(worn(&f), landed, "{effect:?}");
            assert_eq!(left_of(&f, effect), Some(burning), "{effect:?}");
        }
    }
}

#[test]
fn zones_of_two_casters_that_overlap_land_no_burn_on_top_of_each_others() {
    let mut f = standing();
    let (hero, at) = (f.hero, (0, 400));
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, at);
    keep_burn(&mut f, ally, Team::Radiant, AFTER_INTERVAL, 40);
    keep_burn(&mut f, hero, Team::Radiant, AFTER_INTERVAL, 90);
    f.step(1);
    left_of(&f, AFTER_INTERVAL).expect("the burn landed");
    lay_a_later_debuff(&mut f);
    let landed = worn(&f);
    for _ in 1..=10 {
        f.step(1);
        assert_eq!(worn(&f), landed);
    }
    // The hero's takes over when the ally's is gone, and holds past its linger.
    f.step(60);
    let mut worn = f.world.modifiers.get(f.foe).expect("worn").active();
    let burn = worn.find(|held| held.effect_id() == AFTER_INTERVAL);
    assert_eq!(burn.expect("still kept").source, Some(hero));
}
