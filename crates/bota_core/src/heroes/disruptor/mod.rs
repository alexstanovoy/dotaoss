//! Disruptor (`npc_dota_hero_disruptor`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{debuff, dispellable_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const DISRUPTOR: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_DISRUPTOR, 500);

pub const THUNDER_STRIKE: AbilityDef =
    ability_from_data(AbilityId::THUNDER_STRIKE, &data::DISRUPTOR_THUNDER_STRIKE)
        .with_block(BlockTiming::Cast);

pub const GLIMPSE: AbilityDef = ability_from_data(AbilityId::GLIMPSE, &data::DISRUPTOR_GLIMPSE)
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(data::DISRUPTOR_GLIMPSE.cast_range));

pub const KINETIC_FIELD: AbilityDef =
    ability_from_data(AbilityId::KINETIC_FIELD, &data::DISRUPTOR_KINETIC_FIELD);

pub const KINETIC_FENCE: AbilityDef =
    ability_from_data(AbilityId::KINETIC_FENCE, &data::DISRUPTOR_KINETIC_FENCE)
        .with_shard(true)
        .with_hidden(false);

pub const ELECTROMAGNETIC_REPULSION: AbilityDef = ability_from_data(
    AbilityId::ELECTROMAGNETIC_REPULSION,
    &data::DISRUPTOR_ELECTROMAGNETIC_REPULSION,
);

pub const STATIC_STORM: AbilityDef =
    ability_from_data(AbilityId::STATIC_STORM, &data::DISRUPTOR_STATIC_STORM);

pub const ABILITIES: &[AbilityDef] = &[
    THUNDER_STRIKE,
    GLIMPSE,
    KINETIC_FIELD,
    KINETIC_FENCE,
    STATIC_STORM,
    ELECTROMAGNETIC_REPULSION,
];

pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::THUNDER_STRIKE.0,
        "modifier_disruptor_thunder_strike",
    ),
    dispellable_debuff(
        EffectId::THUNDER_STRIKE_SLOW.0,
        "modifier_disruptor_thunder_strike_slow",
    ),
    debuff(EffectId::STATIC_STORM.0, "modifier_disruptor_static_storm"),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::DISRUPTOR,
    key: data::NPC_DOTA_HERO_DISRUPTOR.key,
    unit: &DISRUPTOR,
    abilities: &[
        AbilityId::THUNDER_STRIKE,
        AbilityId::GLIMPSE,
        AbilityId::KINETIC_FIELD,
        AbilityId::KINETIC_FENCE,
        AbilityId::STATIC_STORM,
        AbilityId::ELECTROMAGNETIC_REPULSION,
    ],
    innate: Some(AbilityId::ELECTROMAGNETIC_REPULSION),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_DISRUPTOR,
    ability_data: data::ABILITY_ROWS,
};
