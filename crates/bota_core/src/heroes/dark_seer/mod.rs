//! Dark Seer (`npc_dota_hero_dark_seer`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const VACUUM_DATA: &AbilityData = &data::DARK_SEER_VACUUM;
pub const ION_SHELL_DATA: &AbilityData = &data::DARK_SEER_ION_SHELL;
pub const SURGE_DATA: &AbilityData = &data::DARK_SEER_SURGE;
pub const NORMAL_PUNCH_DATA: &AbilityData = &data::DARK_SEER_NORMAL_PUNCH;
pub const AGGRANDIZE_DATA: &AbilityData = &data::DARK_SEER_AGGRANDIZE;
pub const WALL_OF_REPLICA_DATA: &AbilityData = &data::DARK_SEER_WALL_OF_REPLICA;

pub const DARK_SEER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_DARK_SEER, 580);

pub const VACUUM: AbilityDef = ability_from_data(AbilityId::VACUUM, &data::DARK_SEER_VACUUM);

pub const ION_SHELL: AbilityDef =
    ability_from_data(AbilityId::ION_SHELL, &data::DARK_SEER_ION_SHELL)
        .with_block(BlockTiming::Cast);

pub const SURGE: AbilityDef = ability_from_data(AbilityId::SURGE, &data::DARK_SEER_SURGE);

pub const NORMAL_PUNCH: AbilityDef =
    ability_from_data(AbilityId::NORMAL_PUNCH, &data::DARK_SEER_NORMAL_PUNCH)
        .with_scepter(true)
        .with_hidden(false);

pub const WALL_OF_REPLICA: AbilityDef =
    ability_from_data(AbilityId::WALL_OF_REPLICA, &data::DARK_SEER_WALL_OF_REPLICA);

pub const AGGRANDIZE: AbilityDef =
    ability_from_data(AbilityId::AGGRANDIZE, &data::DARK_SEER_AGGRANDIZE);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::VACUUM,
    AbilityId::ION_SHELL,
    AbilityId::SURGE,
    AbilityId::NORMAL_PUNCH,
    AbilityId::WALL_OF_REPLICA,
    AbilityId::AGGRANDIZE,
];

const ABILITIES: &[AbilityDef] = &[
    VACUUM,
    ION_SHELL,
    SURGE,
    NORMAL_PUNCH,
    WALL_OF_REPLICA,
    AGGRANDIZE,
];

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..debuff(EffectId::DARK_SEER_VACUUM.0, "modifier_dark_seer_vacuum")
    },
    EffectDef {
        dynamic_allegiance: true,
        ..dispellable_debuff(
            EffectId::DARK_SEER_ION_SHELL.0,
            "modifier_dark_seer_ion_shell",
        )
    },
    fleeting(EffectId::DARK_SEER_SURGE.0, "modifier_dark_seer_surge"),
    dispellable_debuff(
        EffectId::DARK_SEER_SURGE_TRAIL.0,
        "modifier_dark_seer_surge_trail",
    ),
    EffectDef {
        strong_dispellable: true,
        ..debuff(
            EffectId::DARK_SEER_NORMAL_PUNCH_STUN.0,
            "modifier_dark_seer_normal_punch_stun",
        )
    },
    dispellable_debuff(
        EffectId::DARK_SEER_WALL_SLOW.0,
        "modifier_dark_seer_wall_slow",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::DARK_SEER,
        key: data::NPC_DOTA_HERO_DARK_SEER.key,
        unit: &DARK_SEER,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::AGGRANDIZE),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_DARK_SEER,
    ability_data: data::ABILITY_ROWS,
};
