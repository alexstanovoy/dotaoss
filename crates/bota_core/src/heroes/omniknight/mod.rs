//! Omniknight (`npc_dota_hero_omniknight`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const PURIFICATION_DATA: &AbilityData = &data::OMNIKNIGHT_PURIFICATION;
pub const REPEL_DATA: &AbilityData = &data::OMNIKNIGHT_MARTYR;
pub const HAMMER_OF_PURITY_DATA: &AbilityData = &data::OMNIKNIGHT_HAMMER_OF_PURITY;
pub const DEGEN_AURA_DATA: &AbilityData = &data::OMNIKNIGHT_DEGEN_AURA;
pub const GUARDIAN_ANGEL_DATA: &AbilityData = &data::OMNIKNIGHT_GUARDIAN_ANGEL;

pub const OMNIKNIGHT: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_OMNIKNIGHT, 567);

pub const PURIFICATION: AbilityDef =
    ability_from_data(AbilityId::PURIFICATION, &data::OMNIKNIGHT_PURIFICATION);

pub const REPEL: AbilityDef = ability_from_data(AbilityId::REPEL, &data::OMNIKNIGHT_MARTYR)
    .with_cast_range(CastRange::Value(
        &data::OMNIKNIGHT_MARTYR_V.ability_cast_range,
    ));

pub const HAMMER_OF_PURITY: AbilityDef = ability_from_data(
    AbilityId::HAMMER_OF_PURITY,
    &data::OMNIKNIGHT_HAMMER_OF_PURITY,
)
.with_attack_windup();

pub const DEGEN_AURA: AbilityDef = AbilityDef {
    max_level: 1,
    granted_at: Some(1),
    ..ability_from_data(AbilityId::DEGEN_AURA, &data::OMNIKNIGHT_DEGEN_AURA)
};

pub const GUARDIAN_ANGEL: AbilityDef =
    ability_from_data(AbilityId::GUARDIAN_ANGEL, &data::OMNIKNIGHT_GUARDIAN_ANGEL);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::PURIFICATION,
    AbilityId::REPEL,
    AbilityId::HAMMER_OF_PURITY,
    AbilityId::GUARDIAN_ANGEL,
    AbilityId::DEGEN_AURA,
];

const ABILITIES: &[AbilityDef] = &[
    PURIFICATION,
    REPEL,
    HAMMER_OF_PURITY,
    GUARDIAN_ANGEL,
    DEGEN_AURA,
];

const EFFECTS: &[EffectDef] = &[
    fleeting(EffectId::OMNIKNIGHT_MARTYR.0, "modifier_omniknight_martyr"),
    dispellable_debuff(
        EffectId::HAMMER_OF_PURITY_SLOW.0,
        "modifier_omniknight_hammer_of_purity_bomb",
    ),
    fleeting(
        EffectId::HAMMER_OF_PURITY_HEAL.0,
        "modifier_omniknight_hammer_of_purity_heal",
    ),
    debuff(
        EffectId::DEGEN_AURA_EFFECT.0,
        "modifier_omniknight_degen_aura_effect",
    ),
    buff(
        EffectId::GUARDIAN_ANGEL_SELF.0,
        "modifier_omninight_guardian_angel_self_buff",
    ),
    buff(
        EffectId::GUARDIAN_ANGEL.0,
        "modifier_omninight_guardian_angel",
    ),
    buff(
        EffectId::PURIFICATION_RECAST.0,
        "modifier_omniknight_purification_recast",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::OMNIKNIGHT,
        key: data::NPC_DOTA_HERO_OMNIKNIGHT.key,
        unit: &OMNIKNIGHT,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::DEGEN_AURA),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_OMNIKNIGHT,
    ability_data: data::ABILITY_ROWS,
};
