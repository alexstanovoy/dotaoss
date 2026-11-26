//! Nyx Assassin (`npc_dota_hero_nyx_assassin`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const NYX_ASSASSIN: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_NYX_ASSASSIN, 540);

pub const NYX_IMPALE: AbilityDef =
    ability_from_data(AbilityId::NYX_IMPALE, &data::NYX_ASSASSIN_IMPALE);

pub const MIND_FLARE: AbilityDef =
    ability_from_data(AbilityId::MIND_FLARE, &data::NYX_ASSASSIN_JOLT)
        .with_block(BlockTiming::Cast);

pub const SPIKED_CARAPACE: AbilityDef = ability_from_data(
    AbilityId::SPIKED_CARAPACE,
    &data::NYX_ASSASSIN_SPIKED_CARAPACE,
);

pub const BURROW: AbilityDef = ability_from_data(AbilityId::BURROW, &data::NYX_ASSASSIN_BURROW)
    .with_scepter(true)
    .with_hidden(false);

pub const UNBURROW: AbilityDef =
    ability_from_data(AbilityId::UNBURROW, &data::NYX_ASSASSIN_UNBURROW)
        .with_scepter(true)
        .with_hidden(false);

pub const VENDETTA: AbilityDef =
    ability_from_data(AbilityId::VENDETTA, &data::NYX_ASSASSIN_VENDETTA);

pub const SCARAB_METABOLISM: AbilityDef = ability_from_data(
    AbilityId::SCARAB_METABOLISM,
    &data::NYX_ASSASSIN_SCARAB_METABOLISM,
);

pub const ABILITIES: &[AbilityDef] = &[
    NYX_IMPALE,
    MIND_FLARE,
    SPIKED_CARAPACE,
    BURROW,
    UNBURROW,
    VENDETTA,
    SCARAB_METABOLISM,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..debuff(EffectId::NYX_IMPALE.0, "modifier_nyx_assassin_impale")
    },
    buff(
        EffectId::NYX_SPIKED_CARAPACE.0,
        "modifier_nyx_assassin_spiked_carapace",
    ),
    buff(EffectId::NYX_BURROW.0, "modifier_nyx_assassin_burrow"),
    buff(EffectId::NYX_VENDETTA.0, "modifier_nyx_assassin_vendetta"),
    buff(
        EffectId::NYX_VENDETTA_FAST.0,
        "modifier_nyx_assassin_vendetta_fast",
    ),
    debuff(
        EffectId::NYX_VENDETTA_BREAK.0,
        "modifier_nyx_assassin_vendetta_break",
    ),
    buff(
        EffectId::NYX_SCARAB_METABOLISM.0,
        "modifier_nyx_assassin_scarab_metabolism",
    ),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::NYX_ASSASSIN,
    key: "npc_dota_hero_nyx_assassin",
    unit: &NYX_ASSASSIN,
    abilities: &[
        AbilityId::NYX_IMPALE,
        AbilityId::MIND_FLARE,
        AbilityId::SPIKED_CARAPACE,
        AbilityId::BURROW,
        AbilityId::UNBURROW,
        AbilityId::VENDETTA,
        AbilityId::SCARAB_METABOLISM,
    ],
    innate: Some(AbilityId::SCARAB_METABOLISM),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_NYX_ASSASSIN,
    ability_data: data::ABILITY_ROWS,
};
