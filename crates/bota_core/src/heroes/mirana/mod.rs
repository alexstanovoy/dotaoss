//! Mirana (`npc_dota_hero_mirana`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, fleeting};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data};

pub const MIRANA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_MIRANA, 700);

pub const STARFALL: AbilityDef = ability_from_data(AbilityId::STARFALL, &data::MIRANA_STARFALL);

pub const SACRED_ARROW: AbilityDef =
    ability_from_data(AbilityId::SACRED_ARROW, &data::MIRANA_ARROW);

pub const LEAP: AbilityDef = ability_from_data(AbilityId::LEAP, &data::MIRANA_LEAP);

pub const CELESTIAL_QUIVER: AbilityDef =
    ability_from_data(AbilityId::CELESTIAL_QUIVER, &data::MIRANA_CELESTIAL_QUIVER)
        .with_attack_windup();

pub const MOONLIGHT_SHADOW: AbilityDef =
    ability_from_data(AbilityId::MOONLIGHT_SHADOW, &data::MIRANA_INVIS);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::STARFALL,
    AbilityId::SACRED_ARROW,
    AbilityId::LEAP,
    AbilityId::CELESTIAL_QUIVER,
    AbilityId::MOONLIGHT_SHADOW,
];

const ABILITIES: &[AbilityDef] = &[
    STARFALL,
    SACRED_ARROW,
    LEAP,
    CELESTIAL_QUIVER,
    MOONLIGHT_SHADOW,
];

const EFFECTS: &[EffectDef] = &[
    buff(EffectId::MIRANA_LEAP.0, "modifier_mirana_leap"),
    fleeting(EffectId::MIRANA_LEAP_BUFF.0, "modifier_mirana_leap_buff"),
    buff(
        EffectId::MOONLIGHT_SHADOW.0,
        "modifier_mirana_moonlight_shadow",
    ),
    buff(
        EffectId::CELESTIAL_QUIVER.0,
        "modifier_mirana_celestial_quiver",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::MIRANA,
        key: data::NPC_DOTA_HERO_MIRANA.key,
        unit: &MIRANA,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::CELESTIAL_QUIVER),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_MIRANA,
    ability_data: data::ABILITY_ROWS,
};
