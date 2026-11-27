//! Phantom Assassin (`npc_dota_hero_phantom_assassin`), Dota 7.42.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, Pierces, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};
use data::NPC_DOTA_HERO_PHANTOM_ASSASSIN as DATA;

pub const D_DAGGER: &AbilityData = &data::PHANTOM_ASSASSIN_STIFLING_DAGGER;
pub const D_STRIKE: &AbilityData = &data::PHANTOM_ASSASSIN_PHANTOM_STRIKE;
pub const D_BLUR: &AbilityData = &data::PHANTOM_ASSASSIN_BLUR;
pub const D_FAN: &AbilityData = &data::PHANTOM_ASSASSIN_FAN_OF_KNIVES;
pub const D_IMMAT: &AbilityData = &data::PHANTOM_ASSASSIN_IMMATERIAL;
pub const D_COUP: &AbilityData = &data::PHANTOM_ASSASSIN_COUP_DE_GRACE;

pub const PHANTOM_ASSASSIN: UnitDef = unit_from_hero_data(&DATA, 700);

pub const STIFLING_DAGGER: AbilityDef = ability_from_data(AbilityId::STIFLING_DAGGER, D_DAGGER)
    .with_pierces(Pierces::Yes)
    .with_block(BlockTiming::Impact)
    .with_cast_range(CastRange::EddaLevels(D_DAGGER.cast_range));

pub const PHANTOM_STRIKE: AbilityDef = ability_from_data(AbilityId::PHANTOM_STRIKE, D_STRIKE)
    .with_targets(TargetFilter::HEROES_AND_BASIC)
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Value(
        &data::PHANTOM_ASSASSIN_PHANTOM_STRIKE_V.ability_cast_range,
    ));

pub const BLUR: AbilityDef = ability_from_data(AbilityId::BLUR, D_BLUR).with_range(0);

pub const FAN_OF_KNIVES: AbilityDef = ability_from_data(AbilityId::FAN_OF_KNIVES, D_FAN)
    .with_hidden(false)
    .with_shard(true)
    .with_scepter(true);

pub const IMMATERIAL: AbilityDef = ability_from_data(AbilityId::IMMATERIAL, D_IMMAT);

pub const COUP_DE_GRACE: AbilityDef = ability_from_data(AbilityId::COUP_DE_GRACE, D_COUP);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::PHANTOM_ASSASSIN,
    key: DATA.key,
    unit: &PHANTOM_ASSASSIN,
    abilities: &[
        AbilityId::STIFLING_DAGGER,
        AbilityId::PHANTOM_STRIKE,
        AbilityId::IMMATERIAL,
        AbilityId::COUP_DE_GRACE,
        AbilityId::BLUR,
        AbilityId::FAN_OF_KNIVES,
    ],
    innate: Some(AbilityId::BLUR),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::STIFLING_DAGGER_SLOW.0,
        "modifier_phantom_assassin_stiflingdagger",
    ),
    fleeting(
        EffectId::PHANTOM_STRIKE.0,
        "modifier_phantom_assassin_phantom_strike",
    ),
    buff(
        EffectId::BLUR_ACTIVE.0,
        "modifier_phantom_assassin_blur_active",
    ),
    buff(EffectId::BLURRED.0, "modifier_phantom_assassin_blurred"),
    debuff(
        EffectId::FAN_OF_KNIVES.0,
        "modifier_phantom_assassin_fan_of_knives",
    ),
    buff(
        EffectId::MARK_OF_DEATH.0,
        "modifier_phantom_assassin_mark_of_death",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        STIFLING_DAGGER,
        PHANTOM_STRIKE,
        BLUR,
        FAN_OF_KNIVES,
        IMMATERIAL,
        COUP_DE_GRACE,
    ],
    effects: EFFECTS,
    data: &DATA,
    ability_data: data::ABILITY_ROWS,
};
