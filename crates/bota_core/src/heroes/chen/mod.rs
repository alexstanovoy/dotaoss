//! Chen (`npc_dota_hero_chen`), Dota 7.42a.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const CHEN: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_CHEN, 510);

pub const PENITENCE: AbilityDef =
    ability_from_data(AbilityId::PENITENCE, &data::CHEN_PENITENCE).with_block(BlockTiming::Impact);

/// Aimed at a creep to convert it, or at an allied hero to bring the converts to it.
pub const HOLY_PERSUASION: AbilityDef =
    ability_from_data(AbilityId::HOLY_PERSUASION, &data::CHEN_HOLY_PERSUASION)
        .with_targets(TargetFilter::HEROES_AND_BASIC);

pub const DIVINE_FAVOR: AbilityDef =
    ability_from_data(AbilityId::DIVINE_FAVOR, &data::CHEN_DIVINE_FAVOR);

pub const ZEALOT: AbilityDef =
    ability_from_data(AbilityId::ZEALOT, &data::CHEN_ZEALOT).with_granted_at(1);

pub const HAND_OF_GOD: AbilityDef =
    ability_from_data(AbilityId::HAND_OF_GOD, &data::CHEN_HAND_OF_GOD);

/// The button Holy Persuasion adds to each creep it converts.
pub const ANOINT: AbilityDef = ability_from_data(AbilityId::ANOINT, &data::CHEN_ANOINT)
    .with_procs_magic_stick(false)
    .with_granted_at(1);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::CHEN,
    key: data::NPC_DOTA_HERO_CHEN.key,
    unit: &CHEN,
    abilities: &[
        AbilityId::PENITENCE,
        AbilityId::HOLY_PERSUASION,
        AbilityId::DIVINE_FAVOR,
        AbilityId::ZEALOT,
        AbilityId::HAND_OF_GOD,
    ],
    innate: Some(AbilityId::ZEALOT),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::PENITENCE.0, "modifier_chen_penitence"),
    buff(
        EffectId::PENITENCE_ATTACK_SPEED.0,
        "modifier_chen_penitence_attack_speed_buff",
    ),
    buff(
        EffectId::DIVINE_FAVOR_AURA.0,
        "modifier_chen_divine_favor_aura",
    ),
    buff(EffectId::DIVINE_FAVOR.0, "modifier_chen_divine_favor_armor"),
    EffectDef {
        dispellable: true,
        ..buff(EffectId::HAND_OF_GOD.0, "modifier_chen_hand_of_god")
    },
    buff(
        EffectId::HAND_OF_GOD_SCEPTER.0,
        "modifier_chen_hand_of_god_debuff_immune",
    ),
    buff(EffectId::HOLY_PERSUASION.0, "modifier_chen_holy_persuasion"),
    buff(
        EffectId::HOLY_PERSUASION_TELEPORT.0,
        "modifier_chen_holy_persuasion_teleport",
    ),
    buff(EffectId::ANOINT.0, "modifier_chen_anoint"),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        PENITENCE,
        HOLY_PERSUASION,
        DIVINE_FAVOR,
        ZEALOT,
        HAND_OF_GOD,
        ANOINT,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_CHEN,
    ability_data: data::ABILITY_ROWS,
};
