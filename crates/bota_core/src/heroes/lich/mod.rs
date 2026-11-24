//! Lich (`npc_dota_hero_lich`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, HitCount, OBSERVER_WARD,
    QUARTERS_A_PIP, TargetFilter, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const LICH_FROST_NOVA: &AbilityData = &data::LICH_FROST_NOVA;
pub const LICH_FROST_SHIELD: &AbilityData = &data::LICH_FROST_SHIELD;
pub const LICH_SINISTER_GAZE: &AbilityData = &data::LICH_SINISTER_GAZE;
pub const LICH_ICE_SPIRE: &AbilityData = &data::LICH_ICE_SPIRE;
pub const LICH_DEATH_CHARGE: &AbilityData = &data::LICH_DEATH_CHARGE;
pub const LICH_CHAIN_FROST: &AbilityData = &data::LICH_CHAIN_FROST;

/// Lich: ranged intelligence hero at Dota 7.42's numbers (attack backswing 0.54s).
pub const LICH: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_LICH, 540);

/// Shard Ice Spire unit (`4` hero hits / `16` creep hits to destroy).
pub const ICE_SPIRE_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    max_hp: 4 * QUARTERS_A_PIP,
    hit_count: Some(HitCount::pips(false)),
    hides: false,
    day_vision: 300,
    night_vision: 300,
    bounty_gold: GoldRange::exactly(0),
    bounty_xp: 0,
    ..OBSERVER_WARD
};

pub const FROST_BLAST: AbilityDef =
    ability_from_data(AbilityId::FROST_BLAST, &data::LICH_FROST_NOVA).with_block(BlockTiming::Cast);

pub const FROST_SHIELD: AbilityDef =
    ability_from_data(AbilityId::FROST_SHIELD, &data::LICH_FROST_SHIELD).with_targets(
        TargetFilter::of(
            &[
                UnitKind::Hero,
                UnitKind::CreepMelee,
                UnitKind::CreepRanged,
                UnitKind::CreepSiege,
                UnitKind::CreepFlagbearer,
                UnitKind::CreepNeutral,
                UnitKind::Tower,
                UnitKind::Barracks,
                UnitKind::Filler,
                UnitKind::Ancient,
            ],
            true,
        ),
    );

pub const SINISTER_GAZE: AbilityDef =
    ability_from_data(AbilityId::SINISTER_GAZE, &data::LICH_SINISTER_GAZE)
        .with_block(BlockTiming::Cast);

pub const ICE_SPIRE: AbilityDef = ability_from_data(AbilityId::ICE_SPIRE, &data::LICH_ICE_SPIRE)
    .with_shard(true)
    .with_hidden(false);

pub const DEATH_CHARGE: AbilityDef =
    ability_from_data(AbilityId::DEATH_CHARGE, &data::LICH_DEATH_CHARGE);

pub const CHAIN_FROST: AbilityDef =
    ability_from_data(AbilityId::CHAIN_FROST, &data::LICH_CHAIN_FROST)
        .with_block(BlockTiming::Impact);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LICH,
    key: data::NPC_DOTA_HERO_LICH.key,
    unit: &LICH,
    abilities: &[
        AbilityId::FROST_BLAST,
        AbilityId::FROST_SHIELD,
        AbilityId::SINISTER_GAZE,
        AbilityId::ICE_SPIRE,
        AbilityId::DEATH_CHARGE,
        AbilityId::CHAIN_FROST,
    ],
    innate: Some(AbilityId::DEATH_CHARGE),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::LICH_FROSTNOVA_SLOW.0,
        "modifier_lich_frostnova_slow",
    ),
    EffectDef {
        dispellable: true,
        ..buff(EffectId::LICH_FROST_SHIELD.0, "modifier_lich_frost_shield")
    },
    dispellable_debuff(
        EffectId::LICH_FROST_SHIELD_SLOW.0,
        "modifier_lich_frost_shield_slow",
    ),
    dispellable_debuff(
        EffectId::LICH_SINISTER_GAZE.0,
        "modifier_lich_sinister_gaze",
    ),
    dispellable_debuff(
        EffectId::LICH_CHAINFROST_SLOW.0,
        "modifier_lich_chainfrost_slow",
    ),
    buff(EffectId::LICH_ICE_SPIRE.0, "modifier_lich_ice_spire"),
    dispellable_debuff(
        EffectId::LICH_ICE_SPIRE_DEBUFF.0,
        "modifier_lich_ice_spire_debuff",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        FROST_BLAST,
        FROST_SHIELD,
        SINISTER_GAZE,
        ICE_SPIRE,
        DEATH_CHARGE,
        CHAIN_FROST,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LICH,
    ability_data: data::ABILITY_ROWS,
};
