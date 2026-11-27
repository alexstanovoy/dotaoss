//! Vengeful Spirit (`npc_dota_hero_vengefulspirit`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

pub const MAGIC_MISSILE_DATA: &AbilityData = &data::VENGEFULSPIRIT_MAGIC_MISSILE;
pub const WAVE_OF_TERROR_DATA: &AbilityData = &data::VENGEFULSPIRIT_WAVE_OF_TERROR;
pub const VENGEANCE_AURA_DATA: &AbilityData = &data::VENGEFULSPIRIT_COMMAND_AURA;
pub const RETRIBUTION_DATA: &AbilityData = &data::VENGEFULSPIRIT_RETRIBUTION;
pub const NETHER_SWAP_DATA: &AbilityData = &data::VENGEFULSPIRIT_NETHER_SWAP;

pub const VENGEFUL_SPIRIT: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_VENGEFULSPIRIT, 640);

pub const MAGIC_MISSILE: AbilityDef = ability_from_data(
    AbilityId::MAGIC_MISSILE,
    &data::VENGEFULSPIRIT_MAGIC_MISSILE,
)
.with_block(BlockTiming::Impact)
.with_cast_range(CastRange::Value(
    &data::VENGEFULSPIRIT_MAGIC_MISSILE_V.ability_cast_range,
));

pub const WAVE_OF_TERROR: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(
        AbilityId::WAVE_OF_TERROR,
        &data::VENGEFULSPIRIT_WAVE_OF_TERROR,
    )
};

pub const VENGEANCE_AURA: AbilityDef = ability_from_data(
    AbilityId::VENGEANCE_AURA,
    &data::VENGEFULSPIRIT_COMMAND_AURA,
);

pub const RETRIBUTION: AbilityDef =
    ability_from_data(AbilityId::RETRIBUTION, &data::VENGEFULSPIRIT_RETRIBUTION);

pub const NETHER_SWAP: AbilityDef = AbilityDef {
    at_an_enemy: false,
    ..ability_from_data(AbilityId::NETHER_SWAP, &data::VENGEFULSPIRIT_NETHER_SWAP)
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true))
        .with_block(BlockTiming::Cast)
}
.with_cast_range(CastRange::Levels(NETHER_SWAP_DATA.cast_range));

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::MAGIC_MISSILE,
    AbilityId::WAVE_OF_TERROR,
    AbilityId::VENGEANCE_AURA,
    AbilityId::RETRIBUTION,
    AbilityId::NETHER_SWAP,
];

const ABILITIES: &[AbilityDef] = &[
    MAGIC_MISSILE,
    WAVE_OF_TERROR,
    VENGEANCE_AURA,
    RETRIBUTION,
    NETHER_SWAP,
];

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::WAVE_OF_TERROR.0,
        "modifier_vengefulspirit_wave_of_terror",
    ),
    fleeting(
        EffectId::WAVE_OF_TERROR_BUFF.0,
        "modifier_vengefulspirit_wave_of_terror_buff",
    ),
    buff(
        EffectId::VENGEANCE_AURA.0,
        "modifier_vengefulspirit_command_aura_effect",
    ),
    debuff(
        EffectId::RETRIBUTION_TRACKER.0,
        "modifier_vengefulspirit_retribution_tracker",
    ),
    fleeting(
        EffectId::NETHER_SWAP_SHIELD.0,
        "modifier_vengefulspirit_nether_swap_damage_reduction",
    ),
    buff(
        EffectId::VENGEANCE_HYBRID.0,
        "modifier_vengefulspirit_hybrid_xp_earn",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::VENGEFUL_SPIRIT,
        key: data::NPC_DOTA_HERO_VENGEFULSPIRIT.key,
        unit: &VENGEFUL_SPIRIT,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::RETRIBUTION),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_VENGEFULSPIRIT,
    ability_data: data::ABILITY_ROWS,
};
