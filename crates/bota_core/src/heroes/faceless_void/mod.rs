//! Faceless Void (`npc_dota_hero_faceless_void`) at Dota 7.42a's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef};

pub const FACELESS_VOID: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_FACELESS_VOID, 560);

pub const BACKTRACK_TALENT: &str = "special_bonus_unique_faceless_void_4";
pub const BACKTRACK_ABILITY: AbilityId = AbilityId::TIME_WALK;

pub const TIME_WALK: AbilityDef =
    ability_from_data(AbilityId::TIME_WALK, &data::FACELESS_VOID_TIME_WALK);

pub const TIME_DILATION: AbilityDef =
    ability_from_data(AbilityId::TIME_DILATION, &data::FACELESS_VOID_TIME_DILATION);

pub const TIME_LOCK: AbilityDef =
    ability_from_data(AbilityId::TIME_LOCK, &data::FACELESS_VOID_TIME_LOCK);

pub const TIME_WALK_REVERSE: AbilityDef = ability_from_data(
    AbilityId::TIME_WALK_REVERSE,
    &data::FACELESS_VOID_TIME_WALK_REVERSE,
)
.with_hidden(false)
.with_scepter(true);

pub const DISTORTION_FIELD: AbilityDef = ability_from_data(
    AbilityId::DISTORTION_FIELD,
    &data::FACELESS_VOID_DISTORTION_FIELD,
);

pub const CHRONOSPHERE: AbilityDef =
    ability_from_data(AbilityId::CHRONOSPHERE, &data::FACELESS_VOID_CHRONOSPHERE);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::FACELESS_VOID,
    key: "npc_dota_hero_faceless_void",
    unit: &FACELESS_VOID,
    abilities: &[
        AbilityId::TIME_WALK,
        AbilityId::TIME_DILATION,
        AbilityId::TIME_LOCK,
        AbilityId::TIME_WALK_REVERSE,
        AbilityId::DISTORTION_FIELD,
        AbilityId::CHRONOSPHERE,
    ],
    innate: Some(AbilityId::DISTORTION_FIELD),
    talents: None,
};

const ABILITIES: &[AbilityDef] = &[
    TIME_WALK,
    TIME_DILATION,
    TIME_LOCK,
    TIME_WALK_REVERSE,
    DISTORTION_FIELD,
    CHRONOSPHERE,
];

const EFFECTS: &[EffectDef] = &[
    buff(EffectId::TIME_WALK.0, "modifier_faceless_void_time_walk"),
    buff(
        EffectId::TIME_WALK_REVERSE_READY.0,
        "modifier_faceless_void_time_walk_shardbuff",
    ),
    dispellable_debuff(
        EffectId::TIME_DILATION_SLOW.0,
        "modifier_faceless_void_time_dilation_slow",
    ),
    buff(
        EffectId::TIME_DILATION_SELFBUFF.0,
        "modifier_faceless_void_time_dilation_selfbuff",
    ),
    EffectDef {
        strong_dispellable: true,
        ..debuff(
            EffectId::TIME_LOCK_FREEZE.0,
            "modifier_faceless_void_timelock_freeze",
        )
    },
    debuff(
        EffectId::CHRONOSPHERE_FREEZE.0,
        "modifier_faceless_void_chronosphere_freeze",
    ),
    buff(
        EffectId::CHRONOSPHERE_SELFBUFF.0,
        "modifier_faceless_void_chronosphere_selfbuff",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_FACELESS_VOID,
    ability_data: data::ABILITY_ROWS,
};
