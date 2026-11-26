//! Primal Beast (`npc_dota_hero_primal_beast`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const ONSLAUGHT_DATA: &AbilityData = &data::PRIMAL_BEAST_ONSLAUGHT;
pub const TRAMPLE_DATA: &AbilityData = &data::PRIMAL_BEAST_TRAMPLE;
pub const UPROAR_DATA: &AbilityData = &data::PRIMAL_BEAST_UPROAR;
pub const ROCK_THROW_DATA: &AbilityData = &data::PRIMAL_BEAST_ROCK_THROW;
pub const ONSLAUGHT_RELEASE_DATA: &AbilityData = &data::PRIMAL_BEAST_ONSLAUGHT_RELEASE;
pub const PULVERIZE_DATA: &AbilityData = &data::PRIMAL_BEAST_PULVERIZE;
pub const COLOSSAL_DATA: &AbilityData = &data::PRIMAL_BEAST_COLOSSAL;

pub const PRIMAL_BEAST: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_PRIMAL_BEAST, 500);

pub const ONSLAUGHT: AbilityDef =
    ability_from_data(AbilityId::ONSLAUGHT, ONSLAUGHT_DATA).with_range(0);

pub const TRAMPLE: AbilityDef = ability_from_data(AbilityId::TRAMPLE, TRAMPLE_DATA);

pub const UPROAR: AbilityDef = ability_from_data(AbilityId::UPROAR, UPROAR_DATA);

pub const ROCK_THROW: AbilityDef = ability_from_data(AbilityId::ROCK_THROW, ROCK_THROW_DATA)
    .with_shard(true)
    .with_hidden(false);

pub const ONSLAUGHT_RELEASE: AbilityDef =
    ability_from_data(AbilityId::ONSLAUGHT_RELEASE, ONSLAUGHT_RELEASE_DATA)
        .with_hidden(false)
        .with_range(0);

pub const PULVERIZE: AbilityDef = AbilityDef {
    resisted_channel: true,
    ..ability_from_data(AbilityId::PULVERIZE, PULVERIZE_DATA).with_block(BlockTiming::Cast)
};

pub const COLOSSAL: AbilityDef = ability_from_data(AbilityId::COLOSSAL, COLOSSAL_DATA);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::ONSLAUGHT,
    AbilityId::TRAMPLE,
    AbilityId::UPROAR,
    AbilityId::ROCK_THROW,
    AbilityId::ONSLAUGHT_RELEASE,
    AbilityId::PULVERIZE,
    AbilityId::COLOSSAL,
];

const ABILITIES: &[AbilityDef] = &[
    ONSLAUGHT,
    TRAMPLE,
    UPROAR,
    ROCK_THROW,
    ONSLAUGHT_RELEASE,
    PULVERIZE,
    COLOSSAL,
];

const EFFECTS: &[EffectDef] = &[
    buff(
        EffectId::ONSLAUGHT_WINDUP.0,
        "modifier_primal_beast_onslaught_windup",
    ),
    buff(
        EffectId::ONSLAUGHT_RUSH.0,
        "modifier_primal_beast_onslaught_movement_adjustable",
    ),
    buff(EffectId::TRAMPLE.0, "modifier_primal_beast_trample"),
    buff(EffectId::UPROAR_STACKS.0, "modifier_primal_beast_uproar"),
    buff(EffectId::UPROAR_ROAR.0, "modifier_primal_beast_roared_self"),
    dispellable_debuff(EffectId::UPROAR_SLOW.0, "modifier_primal_beast_uproar_slow"),
    dispellable_debuff(
        EffectId::UPROAR_BREAK.0,
        "modifier_primal_beast_uproar_break",
    ),
    buff(
        EffectId::PULVERIZE_SELF.0,
        "modifier_primal_beast_pulverize_self",
    ),
    EffectDef {
        strong_dispellable: true,
        ..debuff(
            EffectId::PULVERIZE_TARGET.0,
            "modifier_primal_beast_pulverize",
        )
    },
    buff(EffectId::COLOSSAL.0, "modifier_primal_beast_colossal"),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::PRIMAL_BEAST,
        key: data::NPC_DOTA_HERO_PRIMAL_BEAST.key,
        unit: &PRIMAL_BEAST,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::COLOSSAL),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_PRIMAL_BEAST,
    ability_data: data::ABILITY_ROWS,
};
