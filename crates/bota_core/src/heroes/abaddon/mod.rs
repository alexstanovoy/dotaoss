//! Abaddon (`npc_dota_hero_abaddon`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const MIST_COIL_DATA: &AbilityData = &data::ABADDON_DEATH_COIL;
pub const APHOTIC_SHIELD_DATA: &AbilityData = &data::ABADDON_APHOTIC_SHIELD;
pub const CURSE_OF_AVERNUS_DATA: &AbilityData = &data::ABADDON_FROSTMOURNE;
pub const WITHERING_MIST_DATA: &AbilityData = &data::ABADDON_WITHERING_MIST;
pub const BORROWED_TIME_DATA: &AbilityData = &data::ABADDON_BORROWED_TIME;

pub const ABADDON: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_ABADDON, 410);

pub const MIST_COIL: AbilityDef = ability_from_data(AbilityId::MIST_COIL, MIST_COIL_DATA)
    .with_block(BlockTiming::Impact)
    .with_cast_range(CastRange::Value(
        &data::ABADDON_DEATH_COIL_V.ability_cast_range,
    ));

pub const APHOTIC_SHIELD: AbilityDef =
    ability_from_data(AbilityId::APHOTIC_SHIELD, APHOTIC_SHIELD_DATA);

pub const CURSE_OF_AVERNUS: AbilityDef =
    ability_from_data(AbilityId::CURSE_OF_AVERNUS, CURSE_OF_AVERNUS_DATA);

pub const WITHERING_MIST: AbilityDef =
    ability_from_data(AbilityId::WITHERING_MIST, WITHERING_MIST_DATA);

pub const BORROWED_TIME: AbilityDef =
    ability_from_data(AbilityId::BORROWED_TIME, BORROWED_TIME_DATA).with_cast_while_stunned(true);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::MIST_COIL,
    AbilityId::APHOTIC_SHIELD,
    AbilityId::CURSE_OF_AVERNUS,
    AbilityId::BORROWED_TIME,
    AbilityId::WITHERING_MIST,
];

const ABILITIES: &[AbilityDef] = &[
    MIST_COIL,
    APHOTIC_SHIELD,
    CURSE_OF_AVERNUS,
    BORROWED_TIME,
    WITHERING_MIST,
];

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::MIST_COIL_EFFECT.0,
        "modifier_abaddon_mist_coil_effect",
    ),
    fleeting(
        EffectId::MIST_COIL_ALLY_BUFF.0,
        "modifier_abaddon_mist_coil_ally_buff",
    ),
    fleeting(
        EffectId::APHOTIC_SHIELD.0,
        "modifier_abaddon_aphotic_shield",
    ),
    dispellable_debuff(
        EffectId::CURSE_OF_AVERNUS_DEBUFF.0,
        "modifier_abaddon_frostmourne_debuff_bonus",
    ),
    fleeting(
        EffectId::CURSE_OF_AVERNUS_BUFF.0,
        "modifier_abaddon_frostmourne_buff",
    ),
    dispellable_debuff(
        EffectId::WITHERING_MIST.0,
        "modifier_abaddon_withering_mist_debuff",
    ),
    buff(EffectId::BORROWED_TIME.0, "modifier_abaddon_borrowed_time"),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::ABADDON,
        key: data::NPC_DOTA_HERO_ABADDON.key,
        unit: &ABADDON,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::WITHERING_MIST),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ABADDON,
    ability_data: data::ABILITY_ROWS,
};
