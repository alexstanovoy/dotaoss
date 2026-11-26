//! Io (`npc_dota_hero_wisp`), Dota 7.42.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, EffectDef, HeroDef, TargetFilter, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const WISP: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_WISP, 400);

pub const WISP_TETHER: AbilityDef = ability_from_data(AbilityId::WISP_TETHER, &data::WISP_TETHER)
    .with_targets(TargetFilter::HEROES_AND_BASIC);

pub const WISP_SPIRITS: AbilityDef =
    ability_from_data(AbilityId::WISP_SPIRITS, &data::WISP_SPIRITS);

pub const WISP_OVERCHARGE: AbilityDef =
    ability_from_data(AbilityId::WISP_OVERCHARGE, &data::WISP_OVERCHARGE);

pub const WISP_SPIRITS_IN: AbilityDef =
    ability_from_data(AbilityId::WISP_SPIRITS_IN, &data::WISP_SPIRITS_IN).with_hidden(false);

pub const WISP_SPIRITS_OUT: AbilityDef =
    ability_from_data(AbilityId::WISP_SPIRITS_OUT, &data::WISP_SPIRITS_OUT).with_hidden(false);

pub const WISP_RELOCATE: AbilityDef =
    ability_from_data(AbilityId::WISP_RELOCATE, &data::WISP_RELOCATE)
        .with_range(0)
        .with_teleport(true)
        .with_root_disables(true);

pub const WISP_TETHER_BREAK: AbilityDef =
    ability_from_data(AbilityId::WISP_TETHER_BREAK, &data::WISP_TETHER_BREAK)
        .with_hidden(false)
        .with_immediate(true)
        .with_ignores_channel(true);

pub const WISP_EQUILIBRIUM: AbilityDef =
    ability_from_data(AbilityId::WISP_EQUILIBRIUM, &data::WISP_EQUILIBRIUM).with_granted_at(1);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::WISP,
    key: data::NPC_DOTA_HERO_WISP.key,
    unit: &WISP,
    abilities: &[
        AbilityId::WISP_TETHER,
        AbilityId::WISP_SPIRITS,
        AbilityId::WISP_OVERCHARGE,
        AbilityId::WISP_SPIRITS_IN,
        AbilityId::WISP_SPIRITS_OUT,
        AbilityId::WISP_RELOCATE,
        AbilityId::WISP_TETHER_BREAK,
        AbilityId::WISP_EQUILIBRIUM,
    ],
    innate: Some(AbilityId::WISP_EQUILIBRIUM),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    buff(EffectId::WISP_TETHER.0, "modifier_wisp_tether"),
    buff(EffectId::WISP_TETHER_HASTE.0, "modifier_wisp_tether_haste"),
    dispellable_debuff(EffectId::WISP_TETHER_SLOW.0, "modifier_wisp_tether_slow"),
    buff(EffectId::WISP_SPIRITS.0, "modifier_wisp_spirits"),
    dispellable_debuff(EffectId::WISP_SPIRITS_SLOW.0, "modifier_wisp_spirits_slow"),
    buff(EffectId::WISP_OVERCHARGE.0, "modifier_wisp_overcharge"),
    buff(
        EffectId::WISP_RELOCATE_RETURN.0,
        "modifier_wisp_relocate_return",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        WISP_TETHER,
        WISP_SPIRITS,
        WISP_OVERCHARGE,
        WISP_SPIRITS_IN,
        WISP_SPIRITS_OUT,
        WISP_RELOCATE,
        WISP_TETHER_BREAK,
        WISP_EQUILIBRIUM,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_WISP,
    ability_data: data::ABILITY_ROWS,
};
