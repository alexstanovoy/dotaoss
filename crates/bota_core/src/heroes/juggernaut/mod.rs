//! Juggernaut (`npc_dota_hero_juggernaut`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::buff;
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, HitCount, UnitDef,
    ability_from_data, unit_from_hero_data,
};

pub const BLADE_FURY_DATA: &AbilityData = &data::JUGGERNAUT_BLADE_FURY;
pub const HEALING_WARD_DATA: &AbilityData = &data::JUGGERNAUT_HEALING_WARD;
pub const BLADE_DANCE_DATA: &AbilityData = &data::JUGGERNAUT_BLADE_DANCE;
pub const BLADEFORM_DATA: &AbilityData = &data::JUGGERNAUT_BLADEFORM;
pub const OMNI_SLASH_DATA: &AbilityData = &data::JUGGERNAUT_OMNI_SLASH;

pub const JUGGERNAUT: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_JUGGERNAUT, 840);

pub const HEALING_WARD_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    blocks_camp: true,
    max_hp: 4,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    attack_time: 0,
    attack_speed: 0,
    attack_point: 0,
    attack_backswing: 0,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 325,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 600,
    night_vision: 600,
    collision: crate::rules::COURIER_COLLISION,
    bound: crate::rules::COURIER_BOUND,
    bounty_gold: GoldRange::exactly(75),
    bounty_xp: 75,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

pub const BLADE_FURY: AbilityDef =
    ability_from_data(AbilityId::BLADE_FURY, &data::JUGGERNAUT_BLADE_FURY);

pub const HEALING_WARD: AbilityDef =
    ability_from_data(AbilityId::HEALING_WARD, &data::JUGGERNAUT_HEALING_WARD);

pub const BLADE_DANCE: AbilityDef =
    ability_from_data(AbilityId::BLADE_DANCE, &data::JUGGERNAUT_BLADE_DANCE);

pub const BLADEFORM: AbilityDef =
    ability_from_data(AbilityId::BLADEFORM, &data::JUGGERNAUT_BLADEFORM);

pub const OMNISLASH: AbilityDef =
    ability_from_data(AbilityId::OMNISLASH, &data::JUGGERNAUT_OMNI_SLASH)
        .with_block(BlockTiming::Cast);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::BLADE_FURY,
    AbilityId::HEALING_WARD,
    AbilityId::BLADE_DANCE,
    AbilityId::BLADEFORM,
    AbilityId::OMNISLASH,
];

const ABILITIES: &[AbilityDef] = &[BLADE_FURY, HEALING_WARD, BLADE_DANCE, BLADEFORM, OMNISLASH];

const EFFECTS: &[EffectDef] = &[
    buff(EffectId::BLADE_FURY.0, "modifier_juggernaut_blade_fury"),
    buff(
        EffectId::HEALING_WARD_HEAL.0,
        "modifier_juggernaut_healing_ward_heal",
    ),
    buff(EffectId::BLADEFORM.0, "modifier_juggernaut_bladeform"),
    buff(
        EffectId::BLADEFORM_LINGER.0,
        "modifier_juggernaut_bladeform_linger",
    ),
    buff(EffectId::OMNISLASH.0, "modifier_juggernaut_omnislash"),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::JUGGERNAUT,
        key: data::NPC_DOTA_HERO_JUGGERNAUT.key,
        unit: &JUGGERNAUT,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::BLADEFORM),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_JUGGERNAUT,
    ability_data: data::ABILITY_ROWS,
};
