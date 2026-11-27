//! Monkey King (`npc_dota_hero_monkey_king`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const MONKEY_KING: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_MONKEY_KING, 450);

pub const BOUNDLESS_STRIKE: AbilityDef = ability_from_data(
    AbilityId::BOUNDLESS_STRIKE,
    &data::MONKEY_KING_BOUNDLESS_STRIKE,
)
.with_alt_cast(true);

pub const TREE_DANCE: AbilityDef =
    ability_from_data(AbilityId::TREE_DANCE, &data::MONKEY_KING_TREE_DANCE);

pub const PRIMAL_SPRING: AbilityDef =
    ability_from_data(AbilityId::PRIMAL_SPRING, &data::MONKEY_KING_PRIMAL_SPRING)
        .with_hidden(false);

pub const PRIMAL_SPRING_EARLY: AbilityDef = ability_from_data(
    AbilityId::PRIMAL_SPRING_EARLY,
    &data::MONKEY_KING_PRIMAL_SPRING_EARLY,
)
.with_hidden(false)
.with_immediate(true)
.with_ignores_channel(true);

pub const JINGU_MASTERY: AbilityDef =
    ability_from_data(AbilityId::JINGU_MASTERY, &data::MONKEY_KING_JINGU_MASTERY);

pub const MISCHIEF: AbilityDef =
    ability_from_data(AbilityId::MISCHIEF, &data::MONKEY_KING_MISCHIEF).with_immediate(true);

pub const UNTRANSFORM: AbilityDef =
    ability_from_data(AbilityId::UNTRANSFORM, &data::MONKEY_KING_UNTRANSFORM)
        .with_hidden(false)
        .with_immediate(true);

pub const WUKONGS_COMMAND: AbilityDef = ability_from_data(
    AbilityId::WUKONGS_COMMAND,
    &data::MONKEY_KING_WUKONGS_COMMAND,
)
.with_cast_range(CastRange::Value(
    &data::MONKEY_KING_WUKONGS_COMMAND_V.cast_range,
));

pub const TRANSFIGURATION: AbilityDef = ability_from_data(
    AbilityId::TRANSFIGURATION,
    &data::MONKEY_KING_TRANSFIGURATION,
)
.with_hidden(false);

pub const ABILITIES: &[AbilityDef] = &[
    BOUNDLESS_STRIKE,
    TREE_DANCE,
    PRIMAL_SPRING,
    PRIMAL_SPRING_EARLY,
    JINGU_MASTERY,
    MISCHIEF,
    UNTRANSFORM,
    WUKONGS_COMMAND,
    TRANSFIGURATION,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..debuff(
            EffectId::BOUNDLESS_STRIKE_STUN.0,
            "modifier_monkey_king_boundless_strike_stun",
        )
    },
    buff(
        EffectId::TREE_DANCE_PERCH.0,
        "modifier_monkey_king_bounce_perch",
    ),
    EffectDef {
        strong_dispellable: true,
        ..debuff(
            EffectId::TREE_DANCE_UNPERCHED_STUN.0,
            "modifier_monkey_king_unperched_stunned",
        )
    },
    dispellable_debuff(
        EffectId::PRIMAL_SPRING_SLOW.0,
        "modifier_monkey_king_spring_slow",
    ),
    EffectDef {
        per_source: true,
        ..debuff(
            EffectId::JINGU_MASTERY_COUNTER.0,
            "modifier_monkey_king_quadruple_tap_counter",
        )
    },
    fleeting(
        EffectId::JINGU_MASTERY_BUFF.0,
        "modifier_monkey_king_quadruple_tap_bonuses",
    ),
    buff(
        EffectId::MISCHIEF_TRANSFORM.0,
        "modifier_monkey_king_transform",
    ),
    buff(
        EffectId::WUKONGS_COMMAND_BUFF.0,
        "modifier_monkey_king_fur_army_bonus_damage",
    ),
    buff(
        EffectId::WUKONGS_COMMAND_SOLDIER.0,
        "modifier_monkey_king_fur_army_soldier",
    ),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::MONKEY_KING,
    key: "npc_dota_hero_monkey_king",
    unit: &MONKEY_KING,
    abilities: &[
        AbilityId::BOUNDLESS_STRIKE,
        AbilityId::TREE_DANCE,
        AbilityId::PRIMAL_SPRING,
        AbilityId::JINGU_MASTERY,
        AbilityId::MISCHIEF,
        AbilityId::WUKONGS_COMMAND,
        AbilityId::PRIMAL_SPRING_EARLY,
        AbilityId::UNTRANSFORM,
    ],
    innate: Some(AbilityId::MISCHIEF),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_MONKEY_KING,
    ability_data: data::ABILITY_ROWS,
};
