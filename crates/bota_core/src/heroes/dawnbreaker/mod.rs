//! Dawnbreaker (`npc_dota_hero_dawnbreaker`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const STARBREAKER_DATA: &AbilityData = &data::DAWNBREAKER_FIRE_WREATH;
pub const CELESTIAL_HAMMER_DATA: &AbilityData = &data::DAWNBREAKER_CELESTIAL_HAMMER;
pub const LUMINOSITY_DATA: &AbilityData = &data::DAWNBREAKER_LUMINOSITY;
pub const CONVERGE_DATA: &AbilityData = &data::DAWNBREAKER_CONVERGE;
pub const BREAK_OF_DAWN_DATA: &AbilityData = &data::DAWNBREAKER_BREAK_OF_DAWN;
pub const SOLAR_GUARDIAN_DATA: &AbilityData = &data::DAWNBREAKER_SOLAR_GUARDIAN;
pub const LAND_DATA: &AbilityData = &data::DAWNBREAKER_LAND;

pub const DAWNBREAKER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_DAWNBREAKER, 500);

pub const STARBREAKER: AbilityDef =
    ability_from_data(AbilityId::STARBREAKER, STARBREAKER_DATA).with_range(0);

pub const CELESTIAL_HAMMER: AbilityDef =
    ability_from_data(AbilityId::CELESTIAL_HAMMER, CELESTIAL_HAMMER_DATA).with_range(0);

pub const LUMINOSITY: AbilityDef = ability_from_data(AbilityId::LUMINOSITY, LUMINOSITY_DATA);

pub const CONVERGE: AbilityDef = ability_from_data(AbilityId::CONVERGE, CONVERGE_DATA)
    .with_hidden(false)
    .with_range(0);

pub const BREAK_OF_DAWN: AbilityDef =
    ability_from_data(AbilityId::BREAK_OF_DAWN, BREAK_OF_DAWN_DATA);

pub const SOLAR_GUARDIAN: AbilityDef =
    ability_from_data(AbilityId::SOLAR_GUARDIAN, SOLAR_GUARDIAN_DATA).with_range(0);

pub const DAWNBREAKER_LAND: AbilityDef =
    ability_from_data(AbilityId::DAWNBREAKER_LAND, LAND_DATA).with_hidden(false);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::STARBREAKER,
    AbilityId::CELESTIAL_HAMMER,
    AbilityId::LUMINOSITY,
    AbilityId::CONVERGE,
    AbilityId::BREAK_OF_DAWN,
    AbilityId::SOLAR_GUARDIAN,
    AbilityId::DAWNBREAKER_LAND,
];

const ABILITIES: &[AbilityDef] = &[
    STARBREAKER,
    CELESTIAL_HAMMER,
    LUMINOSITY,
    CONVERGE,
    BREAK_OF_DAWN,
    SOLAR_GUARDIAN,
    DAWNBREAKER_LAND,
];

const EFFECTS: &[EffectDef] = &[
    buff(
        EffectId::STARBREAKER_CASTER.0,
        "modifier_dawnbreaker_fire_wreath_caster",
    ),
    dispellable_debuff(
        EffectId::STARBREAKER_SLOW.0,
        "modifier_dawnbreaker_fire_wreath_slow",
    ),
    EffectDef {
        strong_dispellable: true,
        ..debuff(
            EffectId::STARBREAKER_SMASH_STUN.0,
            "modifier_dawnbreaker_fire_wreath_smash_stun",
        )
    },
    dispellable_debuff(
        EffectId::CELESTIAL_HAMMER_BURN.0,
        "modifier_dawnbreaker_converge",
    ),
    buff(
        EffectId::LUMINOSITY_BUFF.0,
        "modifier_dawnbreaker_luminosity_attack_buff",
    ),
    buff(
        EffectId::BREAK_OF_DAWN.0,
        "modifier_dawnbreaker_break_of_dawn",
    ),
    buff(
        EffectId::SOLAR_GUARDIAN_AIR.0,
        "modifier_dawnbreaker_solar_guardian_air_time",
    ),
    EffectDef {
        strong_dispellable: true,
        ..debuff(
            EffectId::SOLAR_GUARDIAN_STUN.0,
            "modifier_dawnbreaker_solar_guardian_disable",
        )
    },
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::DAWNBREAKER,
        key: data::NPC_DOTA_HERO_DAWNBREAKER.key,
        unit: &DAWNBREAKER,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::BREAK_OF_DAWN),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_DAWNBREAKER,
    ability_data: data::ABILITY_ROWS,
};
