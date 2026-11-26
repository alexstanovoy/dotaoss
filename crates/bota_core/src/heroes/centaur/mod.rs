//! Centaur Warrunner (`npc_dota_hero_centaur`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const HOOF_STOMP_DATA: &AbilityData = &data::CENTAUR_HOOF_STOMP;
pub const DOUBLE_EDGE_DATA: &AbilityData = &data::CENTAUR_DOUBLE_EDGE;
pub const RETALIATE_DATA: &AbilityData = &data::CENTAUR_RETURN;
pub const WORK_HORSE_DATA: &AbilityData = &data::CENTAUR_WORK_HORSE;
pub const CENTAUR_MOUNT_DATA: &AbilityData = &data::CENTAUR_MOUNT;
pub const STAMPEDE_DATA: &AbilityData = &data::CENTAUR_STAMPEDE;
pub const HORSEPOWER_DATA: &AbilityData = &data::CENTAUR_HORSEPOWER;

pub const CENTAUR: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_CENTAUR, 300);

pub const HOOF_STOMP: AbilityDef =
    ability_from_data(AbilityId::HOOF_STOMP, &data::CENTAUR_HOOF_STOMP);

pub const DOUBLE_EDGE: AbilityDef =
    ability_from_data(AbilityId::DOUBLE_EDGE, &data::CENTAUR_DOUBLE_EDGE)
        .with_block(BlockTiming::Cast);

pub const RETALIATE: AbilityDef = ability_from_data(AbilityId::RETALIATE, &data::CENTAUR_RETURN);

pub const WORK_HORSE: AbilityDef =
    ability_from_data(AbilityId::WORK_HORSE, &data::CENTAUR_WORK_HORSE)
        .with_scepter(true)
        .with_hidden(false);

pub const CENTAUR_MOUNT: AbilityDef =
    ability_from_data(AbilityId::CENTAUR_MOUNT, &data::CENTAUR_MOUNT)
        .with_scepter(true)
        .with_hidden(false);

pub const STAMPEDE: AbilityDef = ability_from_data(AbilityId::STAMPEDE, &data::CENTAUR_STAMPEDE);

pub const HORSEPOWER: AbilityDef =
    ability_from_data(AbilityId::HORSEPOWER, &data::CENTAUR_HORSEPOWER);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::HOOF_STOMP,
    AbilityId::DOUBLE_EDGE,
    AbilityId::RETALIATE,
    AbilityId::WORK_HORSE,
    AbilityId::CENTAUR_MOUNT,
    AbilityId::STAMPEDE,
    AbilityId::HORSEPOWER,
];

const ABILITIES: &[AbilityDef] = &[
    HOOF_STOMP,
    DOUBLE_EDGE,
    RETALIATE,
    WORK_HORSE,
    CENTAUR_MOUNT,
    STAMPEDE,
    HORSEPOWER,
];

const EFFECTS: &[EffectDef] = &[
    buff(
        EffectId::HOOF_STOMP_WINDUP.0,
        "modifier_centaur_hoof_stomp_windup",
    ),
    buff(
        EffectId::DOUBLE_EDGE_BUFF.0,
        "modifier_centaur_doubleedge_buff",
    ),
    dispellable_debuff(
        EffectId::DOUBLE_EDGE_SLOW.0,
        "modifier_centaur_doubleedge_slow",
    ),
    buff(EffectId::CENTAUR_STAMPEDE.0, "modifier_centaur_stampede"),
    dispellable_debuff(
        EffectId::CENTAUR_STAMPEDE_SLOW.0,
        "modifier_centaur_stampede_slow",
    ),
    buff(
        EffectId::CENTAUR_WORK_HORSE.0,
        "modifier_centaur_work_horse",
    ),
    buff(EffectId::CENTAUR_CART.0, "modifier_centaur_cart"),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::CENTAUR,
        key: data::NPC_DOTA_HERO_CENTAUR.key,
        unit: &CENTAUR,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::HORSEPOWER),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_CENTAUR,
    ability_data: data::ABILITY_ROWS,
};
