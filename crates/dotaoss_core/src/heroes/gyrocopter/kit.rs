//! What Gyrocopter is made of: his body, his abilities, his talent tree and the hero row.

use dotaoss_proto::{AbilityId, Aim, Attributes, HeroId, UnitKind};

use super::data::{
    GYROCOPTER_AFTERBURNER, GYROCOPTER_CALL_DOWN, GYROCOPTER_FLAK_CANNON,
    GYROCOPTER_HOMING_MISSILE, GYROCOPTER_ROCKET_BARRAGE, GYROCOPTER_SIDE_GUNNER_SPAWN_ABILITY,
    NPC_DOTA_HERO_GYROCOPTER as DATA,
};
use super::numbers::{
    CALL_DOWN_CAST_POINT_MS, CALL_DOWN_COOLDOWN, CALL_DOWN_MANA, CALL_DOWN_RANGE,
    FLAK_CANNON_COOLDOWN, FLAK_CANNON_MANA, FLAK_CANNON_RADIUS, GYROCOPTER_TURN_RATE_BRADS,
    HOMING_MISSILE_COOLDOWN, HOMING_MISSILE_HITS_TO_KILL, HOMING_MISSILE_MANA,
    HOMING_MISSILE_RANGE, ROCKET_BARRAGE_COOLDOWN, ROCKET_BARRAGE_MANA, ROCKET_BARRAGE_RADIUS,
    SIDE_GUNNER_RANGE,
};
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, HitCount, Pierces,
    QUARTERS_A_PIP, Talent, TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed,
    stated_breakable,
};

/// Gyrocopter: ranged agility hero at Dota 7.42's numbers.
/// Attack animation backswing is 0.97s (Liquipedia *Gyrocopter*: 0.2 + 0.97).
pub const GYROCOPTER: UnitDef =
    hero_body!(970, Some(DATA.projectile_speed), GYROCOPTER_TURN_RATE_BRADS);

/// Destroyable Homing Missile unit (`npc_dota_gyrocopter_homing_missile`): 3 hero attacks to kill
/// (creeps/illusions deal 25%). Build 7029 live probe: `hull=24, pad=27, NoUnitCollision=true`
/// (`modifier_gyrocopter_homing_missile`), so `collision` is zeroed while preserving VPK `bound`.
pub const HOMING_MISSILE_UNIT: UnitDef = crate::unit_data::GYROCOPTER_HOMING_MISSILE_DEF
    .with_kind(UnitKind::Ward)
    .with_neutral_ward_target(true)
    .with_blocks_camp(false)
    .with_max_hp(HOMING_MISSILE_HITS_TO_KILL * QUARTERS_A_PIP)
    .with_hit_count(Some(HitCount::pips(false)))
    .with_collision(0)
    .with_takes_orders(false);

const _: () = assert!(!DATA.melee, "Gyrocopter is ranged");

/// Gyrocopter's talents, in his script's order (left of each tier first).
pub const GYROCOPTER_TALENTS: TalentTree = [
    Talent::Hp175,
    Talent::HomingMissileDamage,
    Talent::CallDownCooldown,
    Talent::HomingMissileStun,
    Talent::RocketBarrageDamage,
    Talent::FlakCannonAttacks,
    Talent::AfterburnerSpeed,
    Talent::FlakCannonCooldown,
];

const _: () = {
    let mut at = 0;
    while at < GYROCOPTER_TALENTS.len() {
        assert!(
            str_eq(GYROCOPTER_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Gyrocopter's hero row: his body, four learnable abilities, Afterburner innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::GYROCOPTER,
    key: "npc_dota_hero_gyrocopter",

    unit: &GYROCOPTER,
    abilities: &[
        AbilityId::ROCKET_BARRAGE,
        AbilityId::HOMING_MISSILE,
        AbilityId::FLAK_CANNON,
        AbilityId::CALL_DOWN,
        AbilityId::SIDE_GUNNER,
    ],
    innate: Some(AbilityId::AFTERBURNER),
    talents: Some(&GYROCOPTER_TALENTS),
};

pub const ROCKET_BARRAGE: AbilityDef = AbilityDef {
    behavior: (imported_facts(&GYROCOPTER_ROCKET_BARRAGE))
        .behavior
        .and(crate::Behavior::IMMEDIATE),
    id: AbilityId::ROCKET_BARRAGE,
    key: GYROCOPTER_ROCKET_BARRAGE.key,

    max_level: GYROCOPTER_ROCKET_BARRAGE.max_level,
    passive: false,
    mana: &ROCKET_BARRAGE_MANA,
    cooldown: &ROCKET_BARRAGE_COOLDOWN,
    range: ROCKET_BARRAGE_RADIUS,
    pierces: Pierces::No,
    ..imported_facts(&GYROCOPTER_ROCKET_BARRAGE)
};

pub const HOMING_MISSILE: AbilityDef = AbilityDef {
    id: AbilityId::HOMING_MISSILE,
    key: GYROCOPTER_HOMING_MISSILE.key,

    aim: Aim::Unit,
    max_level: GYROCOPTER_HOMING_MISSILE.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &HOMING_MISSILE_MANA,
    cooldown: &HOMING_MISSILE_COOLDOWN,
    range: HOMING_MISSILE_RANGE,
    pierces: Pierces::No,
    block: BlockTiming::Impact,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&GYROCOPTER_HOMING_MISSILE)
};

pub const FLAK_CANNON: AbilityDef = AbilityDef {
    behavior: (imported_facts(&GYROCOPTER_FLAK_CANNON))
        .behavior
        .and(crate::Behavior::IMMEDIATE),
    id: AbilityId::FLAK_CANNON,
    key: GYROCOPTER_FLAK_CANNON.key,

    max_level: GYROCOPTER_FLAK_CANNON.max_level,
    passive: false,
    mana: &FLAK_CANNON_MANA,
    cooldown: &FLAK_CANNON_COOLDOWN,
    range: FLAK_CANNON_RADIUS,
    pierces: Pierces::Yes,
    ..imported_facts(&GYROCOPTER_FLAK_CANNON)
};

pub const AFTERBURNER: AbilityDef = AbilityDef {
    id: AbilityId::AFTERBURNER,
    key: GYROCOPTER_AFTERBURNER.key,

    max_level: GYROCOPTER_AFTERBURNER.max_level,
    ..imported_facts(&GYROCOPTER_AFTERBURNER)
};

pub const SIDE_GUNNER: AbilityDef = AbilityDef {
    id: AbilityId::SIDE_GUNNER,
    key: GYROCOPTER_SIDE_GUNNER_SPAWN_ABILITY.key,

    max_level: GYROCOPTER_SIDE_GUNNER_SPAWN_ABILITY.max_level,
    range: SIDE_GUNNER_RANGE,
    pierces: Pierces::Yes,
    ..imported_facts(&GYROCOPTER_SIDE_GUNNER_SPAWN_ABILITY)
};

pub const CALL_DOWN: AbilityDef = AbilityDef {
    id: AbilityId::CALL_DOWN,
    key: GYROCOPTER_CALL_DOWN.key,

    aim: Aim::Point,
    max_level: GYROCOPTER_CALL_DOWN.max_level,
    passive: false,
    ultimate: GYROCOPTER_CALL_DOWN.ultimate,
    mana: &CALL_DOWN_MANA,
    cooldown: &CALL_DOWN_COOLDOWN,
    range: CALL_DOWN_RANGE,
    point: CALL_DOWN_CAST_POINT_MS,
    pierces: Pierces::No,
    ..imported_facts(&GYROCOPTER_CALL_DOWN)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (
            &GYROCOPTER_ROCKET_BARRAGE,
            Behavior::NO_TARGET.and(Behavior::IMMEDIATE),
        ),
        (&GYROCOPTER_HOMING_MISSILE, Behavior::UNIT_TARGET),
        (
            &GYROCOPTER_FLAK_CANNON,
            Behavior::NO_TARGET.and(Behavior::IMMEDIATE),
        ),
        (&GYROCOPTER_AFTERBURNER, Behavior::PASSIVE),
        (&GYROCOPTER_SIDE_GUNNER_SPAWN_ABILITY, Behavior::PASSIVE),
        (&GYROCOPTER_CALL_DOWN, Behavior::POINT.and(Behavior::AOE)),
    ];
    let mut at = 0;
    while at < aimed.len() {
        let (data, aim): (&AbilityData, Behavior) = aimed[at];
        assert!(data.behavior.has(aim));
        assert!(
            str_eq(DATA.abilities[at], data.key),
            "slot order as the script's"
        );
        at += 1;
    }
    assert!(DATA.abilities.len() == aimed.len());
    assert!(matches!(
        GYROCOPTER_ROCKET_BARRAGE.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        GYROCOPTER_HOMING_MISSILE.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        GYROCOPTER_HOMING_MISSILE.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        GYROCOPTER_HOMING_MISSILE
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(matches!(
        GYROCOPTER_FLAK_CANNON.pierces_immunity,
        Some(true)
    ));
    assert!(GYROCOPTER_AFTERBURNER.innate);
    assert!(stated_breakable(&GYROCOPTER_AFTERBURNER));
    assert!(stated_breakable(&GYROCOPTER_SIDE_GUNNER_SPAWN_ABILITY));
    assert!(matches!(
        GYROCOPTER_SIDE_GUNNER_SPAWN_ABILITY.pierces_immunity,
        Some(true)
    ));
    assert!(matches!(GYROCOPTER_CALL_DOWN.pierces_immunity, Some(false)));
};
