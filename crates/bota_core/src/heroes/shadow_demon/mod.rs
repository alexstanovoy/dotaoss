//! Shadow Demon (`npc_dota_hero_shadow_demon`): Disruption, Disseminate,
//! Shadow Poison (+ Release), Demonic Cleanse (Aghanim's Shard),
//! Demonic Purge, and Menace innate.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

pub const SHADOW_DEMON: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_SHADOW_DEMON, 500);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SHADOW_DEMON,
    key: data::NPC_DOTA_HERO_SHADOW_DEMON.key,
    unit: &SHADOW_DEMON,
    abilities: &[
        AbilityId::DISRUPTION,
        AbilityId::DISSEMINATE,
        AbilityId::SHADOW_POISON,
        AbilityId::SHADOW_POISON_RELEASE,
        AbilityId::DEMONIC_CLEANSE,
        AbilityId::DEMONIC_PURGE,
        AbilityId::SHADOW_DEMON_MENACE,
    ],
    innate: Some(AbilityId::SHADOW_DEMON_MENACE),
    talents: None,
};

pub const DISRUPTION: AbilityDef =
    ability_from_data(AbilityId::DISRUPTION, &data::SHADOW_DEMON_DISRUPTION)
        .with_block(BlockTiming::Cast)
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true));

pub const DISSEMINATE: AbilityDef =
    ability_from_data(AbilityId::DISSEMINATE, &data::SHADOW_DEMON_DISSEMINATE)
        .with_block(BlockTiming::Cast)
        .with_targets(TargetFilter::HEROES_AND_BASIC)
        .with_cast_range(CastRange::Levels(data::SHADOW_DEMON_DISSEMINATE.cast_range));

pub const SHADOW_POISON: AbilityDef =
    ability_from_data(AbilityId::SHADOW_POISON, &data::SHADOW_DEMON_SHADOW_POISON)
        .with_alt_cast(true);

pub const SHADOW_POISON_RELEASE: AbilityDef = ability_from_data(
    AbilityId::SHADOW_POISON_RELEASE,
    &data::SHADOW_DEMON_SHADOW_POISON_RELEASE,
)
.with_hidden(false);

pub const DEMONIC_CLEANSE: AbilityDef = ability_from_data(
    AbilityId::DEMONIC_CLEANSE,
    &data::SHADOW_DEMON_DEMONIC_CLEANSE,
)
.with_shard(true)
.with_hidden(false)
.with_targets(TargetFilter::HEROES_AND_BASIC);

pub const DEMONIC_PURGE: AbilityDef =
    ability_from_data(AbilityId::DEMONIC_PURGE, &data::SHADOW_DEMON_DEMONIC_PURGE)
        .with_block(BlockTiming::Cast);

pub const SHADOW_DEMON_MENACE: AbilityDef =
    ability_from_data(AbilityId::SHADOW_DEMON_MENACE, &data::SHADOW_DEMON_MENACE);

pub const ABILITIES: &[AbilityDef] = &[
    DISRUPTION,
    DISSEMINATE,
    SHADOW_POISON,
    SHADOW_POISON_RELEASE,
    DEMONIC_CLEANSE,
    DEMONIC_PURGE,
    SHADOW_DEMON_MENACE,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        ignore_status_resistance: true,
        ..debuff(
            EffectId::SHADOW_DEMON_DISRUPTION.0,
            "modifier_shadow_demon_disruption",
        )
    },
    dispellable_debuff(
        EffectId::SHADOW_DEMON_DISSEMINATE.0,
        "modifier_shadow_demon_disseminate",
    ),
    EffectDef {
        per_source: true,
        ..debuff(
            EffectId::SHADOW_DEMON_SHADOW_POISON.0,
            "modifier_shadow_demon_shadow_poison",
        )
    },
    buff(
        EffectId::SHADOW_DEMON_DEMONIC_CLEANSE.0,
        "modifier_shadow_demon_demonic_cleanse",
    ),
    debuff(
        EffectId::SHADOW_DEMON_PURGE_SLOW.0,
        "modifier_shadow_demon_purge_slow",
    ),
    debuff(
        EffectId::SHADOW_DEMON_MENACE.0,
        "modifier_shadow_demon_menace_crushed",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SHADOW_DEMON,
    ability_data: data::ABILITY_ROWS,
};
