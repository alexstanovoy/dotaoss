//! Puck (`npc_dota_hero_puck`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef};

pub const PUCK: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_PUCK, 550);

pub const ILLUSORY_ORB: AbilityDef =
    ability_from_data(AbilityId::ILLUSORY_ORB, &data::PUCK_ILLUSORY_ORB)
        .with_aim(bota_proto::Aim::Vector);
pub const WANING_RIFT: AbilityDef =
    ability_from_data(AbilityId::WANING_RIFT, &data::PUCK_WANING_RIFT);
pub const PHASE_SHIFT: AbilityDef =
    ability_from_data(AbilityId::PHASE_SHIFT, &data::PUCK_PHASE_SHIFT);
pub const ETHEREAL_JAUNT: AbilityDef =
    ability_from_data(AbilityId::ETHEREAL_JAUNT, &data::PUCK_ETHEREAL_JAUNT).with_hidden(false);
pub const PUCKISH: AbilityDef = ability_from_data(AbilityId::PUCKISH, &data::PUCK_PUCKISH)
    .with_max_level(1)
    .with_granted_at(1);
pub const DREAM_COIL: AbilityDef = ability_from_data(AbilityId::DREAM_COIL, &data::PUCK_DREAM_COIL);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::PUCK,
    key: "npc_dota_hero_puck",
    unit: &PUCK,
    abilities: &[
        AbilityId::ILLUSORY_ORB,
        AbilityId::WANING_RIFT,
        AbilityId::PHASE_SHIFT,
        AbilityId::ETHEREAL_JAUNT,
        AbilityId::DREAM_COIL,
        AbilityId::PUCKISH,
    ],
    innate: Some(AbilityId::PUCKISH),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    buff(EffectId::PHASE_SHIFT.0, "modifier_puck_phase_shift"),
    EffectDef {
        stack: crate::StackPolicy::Multiple,
        ..debuff(EffectId::DREAM_COIL.0, "modifier_puck_coiled")
    },
    debuff(
        EffectId::DREAM_COIL_BREAK_STUN.0,
        "modifier_puck_coil_break_stun",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ILLUSORY_ORB,
        WANING_RIFT,
        PHASE_SHIFT,
        ETHEREAL_JAUNT,
        DREAM_COIL,
        PUCKISH,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_PUCK,
    ability_data: data::ABILITY_ROWS,
};
