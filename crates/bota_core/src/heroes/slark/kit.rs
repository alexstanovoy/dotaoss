//! What Slark is made of: his body, his abilities, his talent tree and the hero row.

use bota_proto::{AbilityId, Aim, Attributes, HeroId, UnitKind};

use super::data::{
    NPC_DOTA_HERO_SLARK as DATA, SLARK_DARK_PACT, SLARK_DEPTH_SHROUD, SLARK_ESSENCE_SHIFT,
    SLARK_POUNCE, SLARK_SALTWATER_SHIV, SLARK_SHADOW_DANCE,
};
use super::numbers::{
    DARK_PACT_COOLDOWN, DARK_PACT_MANA, DEPTH_SHROUD_CAST_POINT_MS, DEPTH_SHROUD_COOLDOWN,
    DEPTH_SHROUD_MANA, DEPTH_SHROUD_RANGE, POUNCE_COOLDOWN, POUNCE_MANA, SALTWATER_SHIV_COOLDOWN,
    SALTWATER_SHIV_MANA, SALTWATER_SHIV_RANGE, SHADOW_DANCE_COOLDOWN, SHADOW_DANCE_MANA,
    SLARK_TURN_RATE_BRADS,
};
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityDef, Growth, HERO, HeroDef, Pierces, Talent, TalentTree, TargetFilter, UnitDef, fixed,
    per_tick_of,
};

/// Slark: melee agility hero at Dota 7.42's numbers (1800/1800 vision, 120 base AS).
pub const SLARK: UnitDef = UnitDef {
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
    attack_backswing: 300,
    projectile_speed: None,
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: SLARK_TURN_RATE_BRADS,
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
    ..HERO
};

const _: () = assert!(DATA.melee, "Slark is melee");

/// Slark's talents, in his script's order (left of each tier first).
pub const SLARK_TALENTS: TalentTree = [
    Talent::PounceLeashDuration,
    Talent::DarkPactCooldown,
    Talent::ShadowDanceRegen,
    Talent::DarkPactDamage,
    Talent::ShadowDanceAttackSpeed,
    Talent::EssenceShiftDuration,
    Talent::EssenceShiftAgility,
    Talent::ShadowDanceDuration,
];

const _: () = {
    let mut at = 0;
    while at < SLARK_TALENTS.len() {
        assert!(
            str_eq(SLARK_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Slark's hero row: his body, five slotted abilities (including Shard-granted Depth Shroud),
/// Essence Shift innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SLARK,
    key: "npc_dota_hero_slark",

    unit: &SLARK,
    abilities: &[
        AbilityId::DARK_PACT,
        AbilityId::POUNCE,
        AbilityId::SALTWATER_SHIV,
        AbilityId::DEPTH_SHROUD,
        AbilityId::SHADOW_DANCE,
    ],
    innate: Some(AbilityId::ESSENCE_SHIFT),
    talents: Some(&SLARK_TALENTS),
};

pub const DARK_PACT: AbilityDef = AbilityDef {
    id: AbilityId::DARK_PACT,
    key: SLARK_DARK_PACT.key,

    max_level: SLARK_DARK_PACT.max_level,
    passive: false,
    immediate: true,
    mana: &DARK_PACT_MANA,
    cooldown: &DARK_PACT_COOLDOWN,
    pierces: Pierces::No,
    ..imported_facts(&SLARK_DARK_PACT)
};

pub const POUNCE: AbilityDef = AbilityDef {
    id: AbilityId::POUNCE,
    key: SLARK_POUNCE.key,

    max_level: SLARK_POUNCE.max_level,
    passive: false,
    mana: &POUNCE_MANA,
    cooldown: &POUNCE_COOLDOWN,
    pierces: Pierces::No,
    root_disables: true,
    ..imported_facts(&SLARK_POUNCE)
};

pub const SALTWATER_SHIV: AbilityDef = AbilityDef {
    id: AbilityId::SALTWATER_SHIV,
    key: SLARK_SALTWATER_SHIV.key,

    aim: Aim::Unit,
    max_level: SLARK_SALTWATER_SHIV.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &SALTWATER_SHIV_MANA,
    cooldown: &SALTWATER_SHIV_COOLDOWN,
    range: SALTWATER_SHIV_RANGE,
    pierces: Pierces::No,
    targets: TargetFilter::of(&[UnitKind::Hero], false),
    alt_cast: true,
    ..imported_facts(&SLARK_SALTWATER_SHIV)
};

pub const DEPTH_SHROUD: AbilityDef = AbilityDef {
    id: AbilityId::DEPTH_SHROUD,
    key: SLARK_DEPTH_SHROUD.key,

    aim: Aim::Point,
    max_level: SLARK_DEPTH_SHROUD.max_level,
    passive: false,
    mana: &DEPTH_SHROUD_MANA,
    cooldown: &DEPTH_SHROUD_COOLDOWN,
    range: DEPTH_SHROUD_RANGE,
    point: DEPTH_SHROUD_CAST_POINT_MS,
    pierces: Pierces::Yes,
    granted_by_shard: true,
    ..imported_facts(&SLARK_DEPTH_SHROUD)
};

pub const ESSENCE_SHIFT: AbilityDef = AbilityDef {
    id: AbilityId::ESSENCE_SHIFT,
    key: SLARK_ESSENCE_SHIFT.key,

    max_level: SLARK_ESSENCE_SHIFT.max_level,
    pierces: Pierces::Yes,
    ..imported_facts(&SLARK_ESSENCE_SHIFT)
};

pub const SHADOW_DANCE: AbilityDef = AbilityDef {
    id: AbilityId::SHADOW_DANCE,
    key: SLARK_SHADOW_DANCE.key,

    max_level: SLARK_SHADOW_DANCE.max_level,
    passive: false,
    ultimate: true,
    immediate: true,
    mana: &SHADOW_DANCE_MANA,
    cooldown: &SHADOW_DANCE_COOLDOWN,
    pierces: Pierces::Yes,
    ..imported_facts(&SLARK_SHADOW_DANCE)
};
