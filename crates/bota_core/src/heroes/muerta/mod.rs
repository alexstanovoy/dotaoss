//! Muerta (`npc_dota_hero_muerta`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, gathered};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const MUERTA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_MUERTA, 350);

pub const DEAD_SHOT: AbilityDef = ability_from_data(AbilityId::DEAD_SHOT, &data::MUERTA_DEAD_SHOT)
    .with_block(BlockTiming::Impact)
    .with_cast_range(CastRange::Value(
        &data::MUERTA_DEAD_SHOT_V.ability_cast_range,
    ));

pub const THE_CALLING: AbilityDef =
    ability_from_data(AbilityId::THE_CALLING, &data::MUERTA_THE_CALLING);

pub const GUNSLINGER: AbilityDef =
    ability_from_data(AbilityId::GUNSLINGER, &data::MUERTA_GUNSLINGER);

pub const SPECTRAL_SLUG: AbilityDef =
    ability_from_data(AbilityId::SPECTRAL_SLUG, &data::MUERTA_SPECTRAL_SLUG)
        .with_shard(true)
        .with_hidden(false)
        .with_block(BlockTiming::Impact);

pub const PIERCE_THE_VEIL: AbilityDef =
    ability_from_data(AbilityId::PIERCE_THE_VEIL, &data::MUERTA_PIERCE_THE_VEIL);

pub const SUPERNATURAL: AbilityDef =
    ability_from_data(AbilityId::SUPERNATURAL, &data::MUERTA_SUPERNATURAL);

pub const ABILITIES: &[AbilityDef] = &[
    DEAD_SHOT,
    THE_CALLING,
    GUNSLINGER,
    SPECTRAL_SLUG,
    PIERCE_THE_VEIL,
    SUPERNATURAL,
];

pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::DEAD_SHOT_SLOW.0, "modifier_muerta_dead_shot_slow"),
    dispellable_debuff(EffectId::DEAD_SHOT_FEAR.0, "modifier_muerta_dead_shot_fear"),
    debuff(
        EffectId::THE_CALLING_SLOW.0,
        "modifier_muerta_the_calling_aura_slow",
    ),
    dispellable_debuff(
        EffectId::THE_CALLING_SILENCE.0,
        "modifier_muerta_the_calling_silence",
    ),
    dispellable_debuff(
        EffectId::SPECTRAL_SLUG_ETHEREAL.0,
        "modifier_muerta_spectral_slug_ethereal",
    ),
    buff(
        EffectId::PIERCE_THE_VEIL.0,
        "modifier_muerta_pierce_the_veil_buff",
    ),
    gathered(
        EffectId::SUPERNATURAL_STACKS.0,
        "modifier_muerta_supernatural",
    ),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::MUERTA,
    key: "npc_dota_hero_muerta",
    unit: &MUERTA,
    abilities: &[
        AbilityId::DEAD_SHOT,
        AbilityId::THE_CALLING,
        AbilityId::GUNSLINGER,
        AbilityId::SPECTRAL_SLUG,
        AbilityId::PIERCE_THE_VEIL,
        AbilityId::SUPERNATURAL,
    ],
    innate: Some(AbilityId::SUPERNATURAL),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_MUERTA,
    ability_data: data::ABILITY_ROWS,
};
