//! Venomancer (`npc_dota_hero_venomancer`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef,
    ability_from_data, unit_from_hero_data,
};

pub const VENOMOUS_GALE_DATA: &AbilityData = &data::VENOMANCER_VENOMOUS_GALE;
pub const SNAKEBITE_DATA: &AbilityData = &data::VENOMANCER_SNAKEBITE;
pub const PLAGUE_WARD_DATA: &AbilityData = &data::VENOMANCER_PLAGUE_WARD;
pub const POISON_STING_DATA: &AbilityData = &data::VENOMANCER_POISON_STING;
pub const NOXIOUS_PLAGUE_DATA: &AbilityData = &data::VENOMANCER_NOXIOUS_PLAGUE;

pub const VENOMANCER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_VENOMANCER, 700);

/// Immobile magic-immune Plague Ward summoned by `venomancer_plague_ward` (and Gale Shard).
pub const PLAGUE_WARD_UNIT: UnitDef = UnitDef {
    facing_class: Some(crate::UnitFacingClass::PlagueWard),
    kind: UnitKind::Ward,
    max_hp: 150,
    hp_regen: crate::fixed(crate::Dec::of("0.25")),
    max_mana: 0,
    damage: 16,
    damage_spread: 2,
    attack_range: 600,
    acquisition: 600,
    attack_time: 1400,
    attack_speed: 100,
    attack_point: 300,
    attack_backswing: 500,
    projectile_speed: Some(1900),
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 800,
    night_vision: 800,
    collision: crate::rules::HERO_COLLISION,
    bound: crate::rules::HERO_BOUND,
    bounty_gold: GoldRange { min: 10, max: 10 },
    bounty_xp: 20,
    ..crate::unit::BARE_UNIT
};

pub const VENOMOUS_GALE: AbilityDef =
    ability_from_data(AbilityId::VENOMOUS_GALE, &data::VENOMANCER_VENOMOUS_GALE).with_cast_range(
        CastRange::Value(&data::VENOMANCER_VENOMOUS_GALE_V.ability_cast_range),
    );

pub const SNAKEBITE: AbilityDef =
    ability_from_data(AbilityId::SNAKEBITE, &data::VENOMANCER_SNAKEBITE)
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(SNAKEBITE_DATA.cast_range));

pub const PLAGUE_WARD: AbilityDef =
    ability_from_data(AbilityId::PLAGUE_WARD, &data::VENOMANCER_PLAGUE_WARD);

pub const POISON_STING: AbilityDef =
    ability_from_data(AbilityId::POISON_STING, &data::VENOMANCER_POISON_STING);

pub const NOXIOUS_PLAGUE: AbilityDef =
    ability_from_data(AbilityId::NOXIOUS_PLAGUE, &data::VENOMANCER_NOXIOUS_PLAGUE)
        .with_block(BlockTiming::Impact);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::VENOMOUS_GALE,
    AbilityId::SNAKEBITE,
    AbilityId::PLAGUE_WARD,
    AbilityId::NOXIOUS_PLAGUE,
    AbilityId::POISON_STING,
];

const ABILITIES: &[AbilityDef] = &[
    VENOMOUS_GALE,
    SNAKEBITE,
    PLAGUE_WARD,
    POISON_STING,
    NOXIOUS_PLAGUE,
];

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::VENOMANCER_VENOMOUS_GALE.0,
        "modifier_venomancer_venomous_gale",
    ),
    dispellable_debuff(
        EffectId::VENOMANCER_SNAKEBITE.0,
        "modifier_venomancer_snakebite",
    ),
    dispellable_debuff(
        EffectId::VENOMANCER_POISON_STING.0,
        "modifier_venomancer_poison_sting",
    ),
    dispellable_debuff(
        EffectId::VENOMANCER_POISON_STING_WARD.0,
        "modifier_venomancer_poison_sting_ward",
    ),
    buff(
        EffectId::VENOMANCER_PLAGUE_WARD.0,
        "modifier_venomancer_plague_ward",
    ),
    debuff(
        EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY.0,
        "modifier_venomancer_noxious_plague_primary",
    ),
    debuff(
        EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS.0,
        "modifier_venomancer_noxious_plague_contagious",
    ),
    debuff(
        EffectId::VENOMANCER_NOXIOUS_PLAGUE_SECONDARY.0,
        "modifier_venomancer_noxious_plague_secondary",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::VENOMANCER,
        key: data::NPC_DOTA_HERO_VENOMANCER.key,
        unit: &VENOMANCER,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::POISON_STING),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_VENOMANCER,
    ability_data: data::ABILITY_ROWS,
};
