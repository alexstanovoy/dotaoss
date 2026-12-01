//! Windranger (`npc_dota_hero_windrunner`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const WINDRUNNER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_WINDRUNNER, 300);

pub const SHACKLESHOT: AbilityDef =
    ability_from_data(AbilityId::SHACKLESHOT, &data::WINDRUNNER_SHACKLESHOT)
        .with_block(BlockTiming::Impact);

pub const POWERSHOT: AbilityDef =
    ability_from_data(AbilityId::POWERSHOT, &data::WINDRUNNER_POWERSHOT);

pub const WINDRUN: AbilityDef = ability_from_data(AbilityId::WINDRUN, &data::WINDRUNNER_WINDRUN);

pub const GALE_FORCE: AbilityDef =
    ability_from_data(AbilityId::GALE_FORCE, &data::WINDRUNNER_GALE_FORCE)
        .with_shard(true)
        .with_hidden(false)
        .with_aim(bota_proto::Aim::Vector);

pub const FOCUSFIRE_CANCEL: AbilityDef = ability_from_data(
    AbilityId::FOCUSFIRE_CANCEL,
    &data::WINDRUNNER_FOCUSFIRE_CANCEL,
)
.with_hidden(false);

pub const FOCUSFIRE: AbilityDef =
    ability_from_data(AbilityId::FOCUSFIRE, &data::WINDRUNNER_FOCUSFIRE)
        .with_block(BlockTiming::Cast);

pub const TAILWIND: AbilityDef = ability_from_data(AbilityId::TAILWIND, &data::WINDRUNNER_TAILWIND);

pub const ABILITIES: &[AbilityDef] = &[
    SHACKLESHOT,
    POWERSHOT,
    WINDRUN,
    GALE_FORCE,
    FOCUSFIRE_CANCEL,
    FOCUSFIRE,
    TAILWIND,
];

pub const EFFECTS: &[EffectDef] = &[
    debuff(EffectId::SHACKLESHOT.0, "modifier_windrunner_shackle_shot"),
    dispellable_debuff(
        EffectId::POWERSHOT_SLOW.0,
        "modifier_windrunner_powershot_slow",
    ),
    fleeting(EffectId::WINDRUN.0, "modifier_windrunner_windrun"),
    buff(EffectId::FOCUSFIRE.0, "modifier_windrunner_focusfire"),
    fleeting(EffectId::TAILWIND.0, "modifier_windrunner_tailwind_counter"),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::WINDRUNNER,
    key: "npc_dota_hero_windrunner",
    unit: &WINDRUNNER,
    abilities: &[
        AbilityId::SHACKLESHOT,
        AbilityId::POWERSHOT,
        AbilityId::WINDRUN,
        AbilityId::GALE_FORCE,
        AbilityId::FOCUSFIRE_CANCEL,
        AbilityId::FOCUSFIRE,
        AbilityId::TAILWIND,
    ],
    innate: Some(AbilityId::TAILWIND),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_WINDRUNNER,
    ability_data: data::ABILITY_ROWS,
};
