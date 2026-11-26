//! Medusa (`npc_dota_hero_medusa`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const SPLIT_SHOT_DATA: &AbilityData = &data::MEDUSA_SPLIT_SHOT;
pub const MYSTIC_SNAKE_DATA: &AbilityData = &data::MEDUSA_MYSTIC_SNAKE;
pub const GORGON_GRASP_DATA: &AbilityData = &data::MEDUSA_GORGON_GRASP;
pub const COLD_BLOODED_DATA: &AbilityData = &data::MEDUSA_COLD_BLOODED;
pub const MANA_SHIELD_DATA: &AbilityData = &data::MEDUSA_MANA_SHIELD;
pub const STONE_GAZE_DATA: &AbilityData = &data::MEDUSA_STONE_GAZE;

pub const MEDUSA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_MEDUSA, 500);

pub const SPLIT_SHOT: AbilityDef =
    ability_from_data(AbilityId::SPLIT_SHOT, &data::MEDUSA_SPLIT_SHOT);

pub const MYSTIC_SNAKE: AbilityDef =
    ability_from_data(AbilityId::MYSTIC_SNAKE, &data::MEDUSA_MYSTIC_SNAKE)
        .with_block(BlockTiming::Impact);

pub const GORGON_GRASP: AbilityDef =
    ability_from_data(AbilityId::GORGON_GRASP, &data::MEDUSA_GORGON_GRASP);

pub const COLD_BLOODED: AbilityDef =
    ability_from_data(AbilityId::COLD_BLOODED, &data::MEDUSA_COLD_BLOODED)
        .with_shard(true)
        .with_hidden(false);

pub const MANA_SHIELD: AbilityDef =
    ability_from_data(AbilityId::MANA_SHIELD, &data::MEDUSA_MANA_SHIELD);

pub const STONE_GAZE: AbilityDef =
    ability_from_data(AbilityId::STONE_GAZE, &data::MEDUSA_STONE_GAZE);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::SPLIT_SHOT,
    AbilityId::MYSTIC_SNAKE,
    AbilityId::GORGON_GRASP,
    AbilityId::COLD_BLOODED,
    AbilityId::STONE_GAZE,
    AbilityId::MANA_SHIELD,
];

const ABILITIES: &[AbilityDef] = &[
    SPLIT_SHOT,
    MYSTIC_SNAKE,
    GORGON_GRASP,
    COLD_BLOODED,
    STONE_GAZE,
    MANA_SHIELD,
];

const EFFECTS: &[EffectDef] = &[
    buff(EffectId::MEDUSA_SPLIT_SHOT.0, "modifier_medusa_split_shot"),
    dispellable_debuff(
        EffectId::GORGON_GRASP_ROOT.0,
        "modifier_medusa_gorgon_grasp_root",
    ),
    buff(EffectId::STONE_GAZE.0, "modifier_medusa_stone_gaze"),
    debuff(
        EffectId::STONE_GAZE_FACING.0,
        "modifier_medusa_stone_gaze_facing",
    ),
    debuff(
        EffectId::STONE_GAZE_STONE.0,
        "modifier_medusa_stone_gaze_stone",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::MEDUSA,
        key: data::NPC_DOTA_HERO_MEDUSA.key,
        unit: &MEDUSA,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::MANA_SHIELD),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_MEDUSA,
    ability_data: data::ABILITY_ROWS,
};
