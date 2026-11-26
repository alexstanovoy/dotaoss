//! Anti-Mage (`npc_dota_hero_antimage`), Dota 7.42.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const D_MB: &AbilityData = &data::ANTIMAGE_MANA_BREAK;
pub const D_BLINK: &AbilityData = &data::ANTIMAGE_BLINK;
pub const D_CS: &AbilityData = &data::ANTIMAGE_COUNTERSPELL;
pub const D_PER: &AbilityData = &data::ANTIMAGE_PERSECTUR;
pub const D_MV: &AbilityData = &data::ANTIMAGE_MANA_VOID;

pub const ANTIMAGE: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_ANTIMAGE, 600);

pub const MANA_BREAK: AbilityDef = ability_from_data(AbilityId::MANA_BREAK, D_MB);

pub const ANTIMAGE_BLINK: AbilityDef =
    ability_from_data(AbilityId::ANTIMAGE_BLINK, D_BLINK).with_range(0);

pub const COUNTERSPELL: AbilityDef = ability_from_data(AbilityId::COUNTERSPELL, D_CS);

pub const PERSECUTOR: AbilityDef = ability_from_data(AbilityId::PERSECUTOR, D_PER);

pub const MANA_VOID: AbilityDef =
    ability_from_data(AbilityId::MANA_VOID, D_MV).with_block(BlockTiming::Cast);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ANTIMAGE,
    key: data::NPC_DOTA_HERO_ANTIMAGE.key,
    unit: &ANTIMAGE,
    abilities: &[
        AbilityId::MANA_BREAK,
        AbilityId::ANTIMAGE_BLINK,
        AbilityId::COUNTERSPELL,
        AbilityId::MANA_VOID,
    ],
    innate: Some(AbilityId::PERSECUTOR),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    fleeting(EffectId::COUNTERSPELL.0, "modifier_antimage_counterspell"),
    fleeting(
        EffectId::EMPOWERED_MANA_BREAK.0,
        "modifier_antimage_empowered_mana_break",
    ),
    debuff(
        EffectId::EMPOWERED_MANA_BREAK_DEBUFF.0,
        "modifier_antimage_empowered_mana_break_debuff",
    ),
    dispellable_debuff(
        EffectId::PERSECUTOR_SLOW.0,
        "modifier_antimage_persectur_slow",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        MANA_BREAK,
        ANTIMAGE_BLINK,
        COUNTERSPELL,
        PERSECUTOR,
        MANA_VOID,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ANTIMAGE,
    ability_data: data::ABILITY_ROWS,
};
