//! Outworld Destroyer (`npc_dota_hero_obsidian_destroyer`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{debuff, fleeting, gathered};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const OBSIDIAN_DESTROYER: UnitDef =
    unit_from_hero_data(&data::NPC_DOTA_HERO_OBSIDIAN_DESTROYER, 540);

pub const ARCANE_ORB: AbilityDef =
    ability_from_data(AbilityId::ARCANE_ORB, &data::OBSIDIAN_DESTROYER_ARCANE_ORB)
        .with_procs_magic_stick(false)
        .with_attack_windup();

pub const ASTRAL_IMPRISONMENT: AbilityDef = ability_from_data(
    AbilityId::ASTRAL_IMPRISONMENT,
    &data::OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT,
)
.with_block(BlockTiming::Cast)
.with_cast_range(CastRange::Value(
    &data::OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT_V.ability_cast_range,
));

pub const OBJURGATION: AbilityDef = ability_from_data(
    AbilityId::OBJURGATION,
    &data::OBSIDIAN_DESTROYER_OBJURGATION,
);

pub const EQUILIBRIUM: AbilityDef = ability_from_data(
    AbilityId::EQUILIBRIUM,
    &data::OBSIDIAN_DESTROYER_EQUILIBRIUM,
);

pub const SANITY_ECLIPSE: AbilityDef = ability_from_data(
    AbilityId::SANITY_ECLIPSE,
    &data::OBSIDIAN_DESTROYER_SANITY_ECLIPSE,
);

pub const ABILITIES: &[AbilityDef] = &[
    ARCANE_ORB,
    ASTRAL_IMPRISONMENT,
    OBJURGATION,
    SANITY_ECLIPSE,
    EQUILIBRIUM,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        ignore_status_resistance: true,
        ..debuff(
            EffectId::ASTRAL_IMPRISONMENT_PRISON.0,
            "modifier_obsidian_destroyer_astral_imprisonment_prison",
        )
    },
    EffectDef {
        harmful: true,
        ..gathered(
            EffectId::ASTRAL_MANA_STEAL_DEBUFF.0,
            "modifier_obsidian_destroyer_equilibrium_debuff_counter",
        )
    },
    gathered(
        EffectId::ASTRAL_MANA_STEAL_BUFF.0,
        "modifier_obsidian_destroyer_equilibrium_buff_counter",
    ),
    fleeting(
        EffectId::OBJURGATION_BARRIER.0,
        "modifier_obsidian_destroyer_equilibrium_barrier",
    ),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::OBSIDIAN_DESTROYER,
    key: data::NPC_DOTA_HERO_OBSIDIAN_DESTROYER.key,
    unit: &OBSIDIAN_DESTROYER,
    abilities: &[
        AbilityId::ARCANE_ORB,
        AbilityId::ASTRAL_IMPRISONMENT,
        AbilityId::OBJURGATION,
        AbilityId::SANITY_ECLIPSE,
        AbilityId::EQUILIBRIUM,
    ],
    innate: Some(AbilityId::EQUILIBRIUM),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_OBSIDIAN_DESTROYER,
    ability_data: data::ABILITY_ROWS,
};
