//! Treant Protector (`npc_dota_hero_treant`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::ability::TargetFilter;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef};

pub const TREANT: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_TREANT, 400);

pub const NATURES_GRASP: AbilityDef =
    ability_from_data(AbilityId::NATURES_GRASP, &data::TREANT_NATURES_GRASP);
pub const LEECH_SEED: AbilityDef =
    ability_from_data(AbilityId::LEECH_SEED, &data::TREANT_LEECH_SEED).with_attack_windup();
pub const LIVING_ARMOR: AbilityDef =
    ability_from_data(AbilityId::LIVING_ARMOR, &data::TREANT_LIVING_ARMOR)
        .with_point_or_unit(true)
        .with_at_an_enemy(false)
        .with_targets(TargetFilter::ANY);
pub const EYES_IN_THE_FOREST: AbilityDef = ability_from_data(
    AbilityId::EYES_IN_THE_FOREST,
    &data::TREANT_EYES_IN_THE_FOREST,
)
.with_shard(true)
.with_hidden(false);
pub const NATURES_GUISE: AbilityDef = AbilityDef {
    passive: false,
    ..ability_from_data(AbilityId::NATURES_GUISE, &data::TREANT_NATURES_GUISE)
};
pub const OVERGROWTH: AbilityDef =
    ability_from_data(AbilityId::OVERGROWTH, &data::TREANT_OVERGROWTH);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::TREANT,
    key: "npc_dota_hero_treant",
    unit: &TREANT,
    abilities: &[
        AbilityId::NATURES_GRASP,
        AbilityId::LEECH_SEED,
        AbilityId::LIVING_ARMOR,
        AbilityId::EYES_IN_THE_FOREST,
        AbilityId::NATURES_GUISE,
        AbilityId::OVERGROWTH,
    ],
    innate: Some(AbilityId::NATURES_GUISE),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    buff(
        EffectId::NATURES_GUISE.0,
        "modifier_treant_natures_guise_invis",
    ),
    debuff(
        EffectId::NATURES_GUISE_CD.0,
        "modifier_treant_natures_guise_damage_cooldown",
    ),
    dispellable_debuff(
        EffectId::NATURES_GRASP.0,
        "modifier_treant_natures_grasp_damage",
    ),
    dispellable_debuff(EffectId::LEECH_SEED.0, "modifier_treant_leech_seed_slow"),
    EffectDef {
        dispellable: true,
        ..buff(EffectId::LIVING_ARMOR.0, "modifier_treant_living_armor")
    },
    dispellable_debuff(EffectId::OVERGROWTH.0, "modifier_treant_overgrowth"),
    buff(EffectId::SUPER_BLOOM.0, "modifier_treant_super_bloom"),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        NATURES_GRASP,
        LEECH_SEED,
        LIVING_ARMOR,
        EYES_IN_THE_FOREST,
        NATURES_GUISE,
        OVERGROWTH,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_TREANT,
    ability_data: data::ABILITY_ROWS,
};
