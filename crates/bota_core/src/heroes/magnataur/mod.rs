//! Magnus (`npc_dota_hero_magnataur`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const MAGNATAUR: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_MAGNATAUR, 840);

pub const SHOCKWAVE: AbilityDef =
    ability_from_data(AbilityId::SHOCKWAVE, &data::MAGNATAUR_SHOCKWAVE);

pub const EMPOWER: AbilityDef = ability_from_data(AbilityId::EMPOWER, &data::MAGNATAUR_EMPOWER);

pub const SKEWER: AbilityDef =
    ability_from_data(AbilityId::SKEWER, &data::MAGNATAUR_SKEWER).with_root_disables(true);

pub const HORN_TOSS: AbilityDef =
    ability_from_data(AbilityId::HORN_TOSS, &data::MAGNATAUR_HORN_TOSS)
        .with_scepter(true)
        .with_hidden(false);

pub const REVERSE_POLARITY: AbilityDef = ability_from_data(
    AbilityId::REVERSE_POLARITY,
    &data::MAGNATAUR_REVERSE_POLARITY,
);

pub const SOLID_CORE: AbilityDef =
    ability_from_data(AbilityId::SOLID_CORE, &data::MAGNATAUR_SOLID_CORE);

pub const ABILITIES: &[AbilityDef] = &[
    SHOCKWAVE,
    EMPOWER,
    SKEWER,
    HORN_TOSS,
    REVERSE_POLARITY,
    SOLID_CORE,
];

pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::MAGNATAUR_SHOCKWAVE.0,
        "modifier_magnataur_shockwave",
    ),
    dispellable_debuff(
        EffectId::MAGNATAUR_SHOCKWAVE_PULL.0,
        "modifier_magnataur_shockwave_pull",
    ),
    fleeting(EffectId::MAGNATAUR_EMPOWER.0, "modifier_magnataur_empower"),
    debuff(
        EffectId::MAGNATAUR_SKEWER_IMPACT.0,
        "modifier_magnataur_skewer_impact",
    ),
    dispellable_debuff(
        EffectId::MAGNATAUR_SKEWER_SLOW.0,
        "modifier_magnataur_skewer_slow",
    ),
    debuff(
        EffectId::MAGNATAUR_HORN_TOSS.0,
        "modifier_magnataur_horn_toss",
    ),
    dispellable_debuff(
        EffectId::MAGNATAUR_HORN_TOSS_SLOW.0,
        "modifier_magnataur_horn_toss_slow",
    ),
    EffectDef {
        strong_dispellable: true,
        ..debuff(
            EffectId::MAGNATAUR_RP_STUN.0,
            "modifier_magnataur_reverse_polarity_stun",
        )
    },
    buff(
        EffectId::MAGNATAUR_RP_STATS.0,
        "modifier_magnataur_reverse_polarity_stats",
    ),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::MAGNATAUR,
    key: "npc_dota_hero_magnataur",
    unit: &MAGNATAUR,
    abilities: &[
        AbilityId::SHOCKWAVE,
        AbilityId::EMPOWER,
        AbilityId::SKEWER,
        AbilityId::HORN_TOSS,
        AbilityId::REVERSE_POLARITY,
        AbilityId::SOLID_CORE,
    ],
    innate: Some(AbilityId::SOLID_CORE),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_MAGNATAUR,
    ability_data: data::ABILITY_ROWS,
};
