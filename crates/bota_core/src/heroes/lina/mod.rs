//! Lina (`npc_dota_hero_lina`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const DRAGON_SLAVE_DATA: &AbilityData = &data::LINA_DRAGON_SLAVE;
pub const LIGHT_STRIKE_ARRAY_DATA: &AbilityData = &data::LINA_LIGHT_STRIKE_ARRAY;
pub const FIERY_SOUL_DATA: &AbilityData = &data::LINA_FIERY_SOUL;
pub const FLAME_CLOAK_DATA: &AbilityData = &data::LINA_FLAME_CLOAK;
pub const SLOW_BURN_DATA: &AbilityData = &data::LINA_SLOW_BURN;
pub const LAGUNA_BLADE_DATA: &AbilityData = &data::LINA_LAGUNA_BLADE;

pub const LINA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_LINA, 780);

pub const DRAGON_SLAVE: AbilityDef =
    ability_from_data(AbilityId::DRAGON_SLAVE, &data::LINA_DRAGON_SLAVE);

pub const LIGHT_STRIKE_ARRAY: AbilityDef = ability_from_data(
    AbilityId::LIGHT_STRIKE_ARRAY,
    &data::LINA_LIGHT_STRIKE_ARRAY,
)
.with_cast_range(CastRange::Value(
    &data::LINA_LIGHT_STRIKE_ARRAY_V.ability_cast_range,
));

pub const FIERY_SOUL: AbilityDef = ability_from_data(AbilityId::FIERY_SOUL, &data::LINA_FIERY_SOUL);

pub const FLAME_CLOAK: AbilityDef =
    ability_from_data(AbilityId::FLAME_CLOAK, &data::LINA_FLAME_CLOAK)
        .with_scepter(true)
        .with_hidden(false);

pub const SLOW_BURN: AbilityDef = ability_from_data(AbilityId::SLOW_BURN, &data::LINA_SLOW_BURN);

pub const LAGUNA_BLADE: AbilityDef =
    ability_from_data(AbilityId::LAGUNA_BLADE, &data::LINA_LAGUNA_BLADE)
        .with_block(BlockTiming::Cast);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::DRAGON_SLAVE,
    AbilityId::LIGHT_STRIKE_ARRAY,
    AbilityId::FIERY_SOUL,
    AbilityId::FLAME_CLOAK,
    AbilityId::LAGUNA_BLADE,
    AbilityId::SLOW_BURN,
];

const ABILITIES: &[AbilityDef] = &[
    DRAGON_SLAVE,
    LIGHT_STRIKE_ARRAY,
    FIERY_SOUL,
    FLAME_CLOAK,
    LAGUNA_BLADE,
    SLOW_BURN,
];

const EFFECTS: &[EffectDef] = &[
    buff(EffectId::LINA_FIERY_SOUL.0, "modifier_lina_fiery_soul"),
    buff(EffectId::LINA_FLAME_CLOAK.0, "modifier_lina_flame_cloak"),
    EffectDef {
        stack: crate::StackPolicy::Multiple,
        ..dispellable_debuff(EffectId::LINA_SLOW_BURN.0, "modifier_lina_slow_burn")
    },
    debuff(EffectId::LINA_LAGUNA_BLADE.0, "modifier_lina_laguna_blade"),
    buff(
        EffectId::LINA_SUPER_CHARGED.0,
        "modifier_lina_super_charged",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::LINA,
        key: data::NPC_DOTA_HERO_LINA.key,
        unit: &LINA,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::SLOW_BURN),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LINA,
    ability_data: data::ABILITY_ROWS,
};
