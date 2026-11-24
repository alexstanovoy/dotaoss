//! Night Stalker (`npc_dota_hero_night_stalker`), Dota 7.42.

pub mod data;

use bota_proto::{AbilityId, Aim, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const NIGHT_STALKER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_NIGHT_STALKER, 550);

pub const VOID: AbilityDef = ability_from_data(AbilityId::VOID, &data::NIGHT_STALKER_VOID)
    .with_aim(Aim::Point)
    .with_point_or_unit(true)
    .with_block(BlockTiming::Cast);

pub const CRIPPLING_FEAR: AbilityDef = ability_from_data(
    AbilityId::CRIPPLING_FEAR,
    &data::NIGHT_STALKER_CRIPPLING_FEAR,
);

pub const MIDNIGHT_FEAST: AbilityDef = ability_from_data(
    AbilityId::MIDNIGHT_FEAST,
    &data::NIGHT_STALKER_MIDNIGHT_FEAST,
)
.with_passive(false)
.with_aim(Aim::Unit)
.with_at_an_enemy(true);

pub const HUNTER_IN_THE_NIGHT: AbilityDef = ability_from_data(
    AbilityId::HUNTER_IN_THE_NIGHT,
    &data::NIGHT_STALKER_HUNTER_IN_THE_NIGHT,
)
.with_granted_at(1);

pub const DARK_ASCENSION: AbilityDef =
    ability_from_data(AbilityId::DARK_ASCENSION, &data::NIGHT_STALKER_DARKNESS);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::NIGHT_STALKER,
    key: data::NPC_DOTA_HERO_NIGHT_STALKER.key,
    unit: &NIGHT_STALKER,
    abilities: &[
        AbilityId::VOID,
        AbilityId::CRIPPLING_FEAR,
        AbilityId::MIDNIGHT_FEAST,
        AbilityId::HUNTER_IN_THE_NIGHT,
        AbilityId::DARK_ASCENSION,
    ],
    innate: Some(AbilityId::HUNTER_IN_THE_NIGHT),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::NIGHT_STALKER_VOID.0,
        "modifier_night_stalker_void",
    ),
    buff(
        EffectId::CRIPPLING_FEAR_AURA.0,
        "modifier_night_stalker_crippling_fear_aura",
    ),
    debuff(
        EffectId::CRIPPLING_FEAR.0,
        "modifier_night_stalker_crippling_fear",
    ),
    buff(
        EffectId::DARK_ASCENSION.0,
        "modifier_night_stalker_darkness",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        VOID,
        CRIPPLING_FEAR,
        MIDNIGHT_FEAST,
        HUNTER_IN_THE_NIGHT,
        DARK_ASCENSION,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_NIGHT_STALKER,
    ability_data: data::ABILITY_ROWS,
};
