//! What Razor is made of: his body, his five abilities, his talent tree and the hero row.

use bota_proto::{AbilityId, Aim, Attributes, HeroId};

use super::data::{
    NPC_DOTA_HERO_RAZOR as DATA, RAZOR_EYE_OF_THE_STORM, RAZOR_PLASMA_FIELD, RAZOR_STATIC_LINK,
    RAZOR_STORM_SURGE, RAZOR_UNSTABLE_CURRENT,
};
use super::numbers::{
    EYE_OF_THE_STORM_COOLDOWN, EYE_OF_THE_STORM_MANA, EYE_OF_THE_STORM_RADIUS,
    PLASMA_FIELD_CAST_POINT_MS, PLASMA_FIELD_COOLDOWN, PLASMA_FIELD_MANA, PLASMA_FIELD_RADIUS,
    RAZOR_TURN_RATE_BRADS, STATIC_LINK_CAST_POINT_MS, STATIC_LINK_COOLDOWN, STATIC_LINK_MANA,
    STATIC_LINK_RANGE,
};
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, ModifierKind, Pierces,
    Talent, TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
    stated_breakable,
};

/// Razor: ranged agility hero at Dota 7.42's numbers.
/// Attack animation backswing is 0.7s (Dota 7.42: 0.3 + 0.7).
pub const RAZOR: UnitDef = UnitDef {
    attributes: Attributes {
        strength: fixed(DATA.strength),
        agility: fixed(DATA.agility),
        intelligence: fixed(DATA.intelligence),
    },
    primary: DATA.primary,
    max_hp: DATA.health,
    max_mana: DATA.mana,
    hp_regen: per_tick_of(DATA.health_regen),
    mana_regen: per_tick_of(DATA.mana_regen),
    damage: DATA.damage_min,
    damage_spread: DATA.damage_max - DATA.damage_min,
    attack_range: DATA.attack_range,
    acquisition: DATA.acquisition,
    attack_time: DATA.attack_rate.0,
    attack_speed: DATA.base_attack_speed,
    attack_point: DATA.attack_point.0,
    attack_backswing: 700,
    projectile_speed: Some(DATA.projectile_speed),
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: RAZOR_TURN_RATE_BRADS,
    day_vision: DATA.day_vision,
    night_vision: DATA.night_vision,
    per_level: Growth {
        attributes: Attributes {
            strength: fixed(DATA.strength_gain),
            agility: fixed(DATA.agility_gain),
            intelligence: fixed(DATA.intelligence_gain),
        },
        ..NO_GROWTH
    },
    innate: &[ModifierKind::UnstableCurrent],
    ..HERO
};

const _: () = assert!(!DATA.melee, "Razor attacks at range with a projectile");

/// Razor's talents, in his script's order (left of each tier first).
pub const RAZOR_TALENTS: TalentTree = [
    Talent::Armor4,
    Talent::PlasmaFieldSlowDuration,
    Talent::Strength12,
    Talent::StaticLinkDrainRate,
    Talent::EyeOfTheStormInterval,
    Talent::StormSurgeDamageAndSlow,
    Talent::StaticLinkAttackSpeed,
    Talent::PlasmaFieldSecondRing,
];

const _: () = {
    let mut at = 0;
    while at < RAZOR_TALENTS.len() {
        assert!(
            str_eq(RAZOR_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Razor's hero row: his body, four slotted abilities, Unstable Current innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::RAZOR,
    key: "npc_dota_hero_razor",

    unit: &RAZOR,
    abilities: &[
        AbilityId::PLASMA_FIELD,
        AbilityId::STATIC_LINK,
        AbilityId::STORM_SURGE,
        AbilityId::EYE_OF_THE_STORM,
    ],
    innate: Some(AbilityId::UNSTABLE_CURRENT),
    talents: Some(&RAZOR_TALENTS),
};

pub const PLASMA_FIELD: AbilityDef = AbilityDef {
    id: AbilityId::PLASMA_FIELD,
    key: RAZOR_PLASMA_FIELD.key,

    max_level: RAZOR_PLASMA_FIELD.max_level,
    passive: false,
    immediate: true,
    mana: &PLASMA_FIELD_MANA,
    cooldown: &PLASMA_FIELD_COOLDOWN,
    range: PLASMA_FIELD_RADIUS,
    point: PLASMA_FIELD_CAST_POINT_MS,
    pierces: Pierces::No,
    ..imported_facts(&RAZOR_PLASMA_FIELD)
};

pub const STATIC_LINK: AbilityDef = AbilityDef {
    id: AbilityId::STATIC_LINK,
    key: RAZOR_STATIC_LINK.key,

    aim: Aim::Unit,
    max_level: RAZOR_STATIC_LINK.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &STATIC_LINK_MANA,
    cooldown: &STATIC_LINK_COOLDOWN,
    range: STATIC_LINK_RANGE,
    point: STATIC_LINK_CAST_POINT_MS,
    pierces: Pierces::Yes,
    block: BlockTiming::Cast,
    targets: TargetFilter::of(&[bota_proto::UnitKind::Hero], false),
    ..imported_facts(&RAZOR_STATIC_LINK)
};

pub const STORM_SURGE: AbilityDef = AbilityDef {
    id: AbilityId::STORM_SURGE,
    key: RAZOR_STORM_SURGE.key,

    max_level: RAZOR_STORM_SURGE.max_level,
    pierces: Pierces::No,
    ..imported_facts(&RAZOR_STORM_SURGE)
};

pub const UNSTABLE_CURRENT: AbilityDef = AbilityDef {
    id: AbilityId::UNSTABLE_CURRENT,
    key: RAZOR_UNSTABLE_CURRENT.key,

    max_level: RAZOR_UNSTABLE_CURRENT.max_level,
    ..imported_facts(&RAZOR_UNSTABLE_CURRENT)
};

pub const EYE_OF_THE_STORM: AbilityDef = AbilityDef {
    id: AbilityId::EYE_OF_THE_STORM,
    key: RAZOR_EYE_OF_THE_STORM.key,

    max_level: RAZOR_EYE_OF_THE_STORM.max_level,
    passive: false,
    immediate: true,
    ultimate: RAZOR_EYE_OF_THE_STORM.ultimate,
    mana: &EYE_OF_THE_STORM_MANA,
    cooldown: &EYE_OF_THE_STORM_COOLDOWN,
    range: EYE_OF_THE_STORM_RADIUS,
    pierces: Pierces::Yes,
    ..imported_facts(&RAZOR_EYE_OF_THE_STORM)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (
            &RAZOR_PLASMA_FIELD,
            Behavior::NO_TARGET.and(Behavior::IMMEDIATE),
        ),
        (&RAZOR_STATIC_LINK, Behavior::UNIT_TARGET),
        (&RAZOR_STORM_SURGE, Behavior::PASSIVE),
        (&RAZOR_UNSTABLE_CURRENT, Behavior::PASSIVE),
        (
            &RAZOR_EYE_OF_THE_STORM,
            Behavior::NO_TARGET.and(Behavior::IMMEDIATE),
        ),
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
    assert!(matches!(RAZOR_PLASMA_FIELD.pierces_immunity, Some(false)));
    assert!(matches!(RAZOR_STATIC_LINK.pierces_immunity, Some(true)));
    assert!(matches!(
        RAZOR_STATIC_LINK.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(RAZOR_STATIC_LINK.target_types.is(UnitTargets::HERO));
    assert!(stated_breakable(&RAZOR_STORM_SURGE));
    assert!(RAZOR_UNSTABLE_CURRENT.innate);
    assert!(stated_breakable(&RAZOR_UNSTABLE_CURRENT));
    assert!(matches!(
        RAZOR_EYE_OF_THE_STORM.pierces_immunity,
        Some(true)
    ));
};
