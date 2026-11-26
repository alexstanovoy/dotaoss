//! Spectre (`npc_dota_hero_spectre`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const SPECTRE: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_SPECTRE, 700);

pub const SPECTRAL_DAGGER: AbilityDef =
    ability_from_data(AbilityId::SPECTRAL_DAGGER, &data::SPECTRE_SPECTRAL_DAGGER)
        .with_point_or_unit(true)
        .with_block(BlockTiming::Impact);

pub const SHADOW_STEP: AbilityDef =
    ability_from_data(AbilityId::SHADOW_STEP, &data::SPECTRE_SHADOW_STEP)
        .with_block(BlockTiming::Cast);

pub const DISPERSION: AbilityDef =
    ability_from_data(AbilityId::DISPERSION, &data::SPECTRE_DISPERSION)
        .with_passive(false)
        .with_immediate(true);

pub const REALITY: AbilityDef = ability_from_data(AbilityId::REALITY, &data::SPECTRE_REALITY)
    .with_hidden(false)
    .with_immediate(true);

pub const HAUNT: AbilityDef = ability_from_data(AbilityId::HAUNT, &data::SPECTRE_HAUNT);

pub const DESOLATE: AbilityDef = ability_from_data(AbilityId::DESOLATE, &data::SPECTRE_DESOLATE);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SPECTRE,
    key: data::NPC_DOTA_HERO_SPECTRE.key,
    unit: &SPECTRE,
    abilities: &[
        AbilityId::SPECTRAL_DAGGER,
        AbilityId::SHADOW_STEP,
        AbilityId::DISPERSION,
        AbilityId::REALITY,
        AbilityId::HAUNT,
        AbilityId::DESOLATE,
    ],
    innate: Some(AbilityId::DESOLATE),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::SPECTRAL_DAGGER_TRACK.0,
        "modifier_spectre_spectral_dagger",
    ),
    dispellable_debuff(
        EffectId::SPECTRAL_DAGGER_PATH.0,
        "modifier_spectre_spectral_dagger_in_path",
    ),
    buff(
        EffectId::SPECTRAL_DAGGER_HASTE.0,
        "modifier_spectre_spectral_dagger_haste",
    ),
    crate::effect::hidden(
        EffectId::SPECTRAL_DAGGER_FREE_PATHING.0,
        "bota_spectral_dagger_free_pathing",
    ),
    buff(
        EffectId::DISPERSION_BOOST.0,
        "modifier_spectre_dispersion_boost",
    ),
    dispellable_debuff(EffectId::HAUNT_FEAR.0, "modifier_spectre_haunt_fear"),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        SPECTRAL_DAGGER,
        SHADOW_STEP,
        DISPERSION,
        REALITY,
        HAUNT,
        DESOLATE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SPECTRE,
    ability_data: data::ABILITY_ROWS,
};
