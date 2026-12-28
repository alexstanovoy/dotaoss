//! The attack cycle: exact counts at every speed, and the backswing hold.

use dotaoss_core::{MELEE_CREEP, UnitDef, attack_gain, beats};

use crate::game::{Entity, World};
use dotaoss_proto::{Team, Vec2};

use super::support::{ANVIL, swing_at};

/// A melee attacker worth one point a strike, at a cycle of its own.
const fn pace(attack_time: u32, attack_point: u32, attack_backswing: u32) -> UnitDef {
    UnitDef {
        attack_time,
        attack_point,
        attack_backswing,
        damage: 1,
        damage_spread: 0,
        ..MELEE_CREEP
    }
}

const HERO_PACE: UnitDef = pace(2100, 300, 400);
const CREEP_PACE: UnitDef = pace(1000, 466, 500);
const FOUNTAIN_PACE: UnitDef = pace(166, 33, 66);
const FAST_PACE: UnitDef = pace(150, 50, 50);
const TOWER_PACE: UnitDef = pace(966, 200, 133);
const SIEGE_PACE: UnitDef = pace(3000, 700, 500);

const PACES: [&UnitDef; 6] = [
    &HERO_PACE,
    &CREEP_PACE,
    &FOUNTAIN_PACE,
    &FAST_PACE,
    &TOWER_PACE,
    &SIEGE_PACE,
];

const SPEEDS: [i32; 19] = [
    20, 21, 22, 33, 57, 99, 100, 101, 133, 150, 200, 299, 333, 400, 499, 500, 600, 699, 700,
];

/// Stands an attacker of a kind at a speed against an anvil in reach, set
/// on it and looking at it.
fn duel(attacker: &'static UnitDef, speed: i32) -> (World, Entity, Entity) {
    let mut world = World::new(&crate::KITS);
    let at = Vec2::from_ints(5000, 5000);
    let from = world.spawn_unit(attacker, Team::Radiant, at);
    let on = world.spawn_unit(&ANVIL, Team::Dire, Vec2::from_ints(5100, 5000));
    swing_at(&mut world, from, speed);
    world.settle();
    world.set_target(from, on);
    (world, from, on)
}

/// Points taken off an entity since it stood up full.
fn taken(world: &World, on: Entity) -> i32 {
    let stats = world.stats.get(on).expect("settled");
    let health = world.health.get(on).expect("standing");
    (stats.max_hp - health.hp).to_int()
}

/// Strikes a cycle lands by the end of so many steps, the windup beginning
/// on the first step and adding nothing that step.
fn closed_form(steps: u32, gain: u32, hit_at: u32, len: u32) -> i32 {
    let elapsed = (steps - 1) * gain;
    if elapsed < hit_at {
        0
    } else {
        ((elapsed - hit_at) / len + 1) as i32
    }
}

#[test]
fn strikes_match_the_closed_form_at_every_speed() {
    for def in PACES {
        for speed in SPEEDS {
            let (mut world, from, on) = duel(def, speed);
            let stats = *world.stats.get(from).expect("settled");
            assert_eq!(stats.attack_speed, dotaoss_proto::Fixed::from_int(speed));
            let gain = attack_gain(dotaoss_proto::Fixed::from_int(speed));
            let hit_at = beats(def.attack_point);
            let len = beats(def.attack_time);
            for step in 1..=400 {
                world.step();
                assert_eq!(
                    taken(&world, on),
                    closed_form(step, gain, hit_at, len),
                    "attack_time {} at speed {speed}, step {step}",
                    def.attack_time
                );
            }
        }
    }
}

#[test]
fn a_fast_cycle_lands_two_strikes_in_one_tick() {
    let (mut world, _from, on) = duel(&FAST_PACE, 700);
    let mut best = 0;
    let mut before = 0;
    for _ in 0..60 {
        world.step();
        let now = taken(&world, on);
        best = best.max(now - before);
        before = now;
    }
    assert_eq!(best, 2, "at 1.55 strikes a tick some tick carries two");
}

#[test]
fn every_orb_ability_carries_attack_behavior_flag() {
    use crate::game::HitEffect;

    let orbs = [
        HitEffect::PoisonAttack {
            level: 0,
            shard: false,
        },
        HitEffect::Jinada { level: 0 },
        HitEffect::FrostArrows {
            level: 0,
            scepter: false,
            ignore_base_armor: false,
        },
        HitEffect::HammerOfPurity { level: 0 },
        HitEffect::LiquidFire { level: 0 },
        HitEffect::LiquidIce { level: 0 },
        HitEffect::BurningSpear { level: 0 },
        HitEffect::ChillingTouch { level: 0 },
        HitEffect::InfernalBlade { level: 0 },
        HitEffect::CelestialQuiver { damage: 0 },
        HitEffect::GlaivesOfWisdom {
            level: 0,
            bounce_left: 0,
        },
        HitEffect::ArcaneOrb,
        HitEffect::SearingArrows {
            bonus_damage: 0,
            multishot: false,
        },
        HitEffect::LeechSeed { level: 0 },
        HitEffect::Impetus {
            level: 0,
            from: Vec2::ZERO,
        },
    ];
    for effect in orbs {
        let id = effect.orb_ability().expect("orb ability");
        let def = dotaoss_core::ability_def(id).expect("ability def");
        assert!(
            def.behavior.has(dotaoss_core::Behavior::ATTACK),
            "{id:?} must carry Behavior::ATTACK so incoming projectile is_attack stays true"
        );
    }
    assert_eq!(HitEffect::None.orb_ability(), None);
    assert_eq!(HitEffect::Marksmanship.orb_ability(), None);
}
