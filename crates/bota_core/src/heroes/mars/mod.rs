//! Mars (`npc_dota_hero_mars`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, Aim, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const MARS_SPEAR_DATA: &AbilityData = &data::MARS_SPEAR;
pub const GODS_REBUKE_DATA: &AbilityData = &data::MARS_GODS_REBUKE;
pub const BULWARK_DATA: &AbilityData = &data::MARS_BULWARK;
pub const DAUNTLESS_DATA: &AbilityData = &data::MARS_DAUNTLESS;
pub const ARENA_OF_BLOOD_DATA: &AbilityData = &data::MARS_ARENA_OF_BLOOD;

pub const MARS: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_MARS, 500);

pub const MARS_SPEAR: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(AbilityId::MARS_SPEAR, &data::MARS_SPEAR)
};

pub const GODS_REBUKE: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(AbilityId::GODS_REBUKE, &data::MARS_GODS_REBUKE)
};

pub const BULWARK: AbilityDef = AbilityDef {
    aim: Aim::Point,
    immediate: true,
    toggle: true,
    range: 0,
    ..ability_from_data(AbilityId::BULWARK, &data::MARS_BULWARK)
};

pub const DAUNTLESS: AbilityDef = ability_from_data(AbilityId::DAUNTLESS, &data::MARS_DAUNTLESS);

pub const ARENA_OF_BLOOD: AbilityDef =
    ability_from_data(AbilityId::ARENA_OF_BLOOD, &data::MARS_ARENA_OF_BLOOD);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::MARS_SPEAR,
    AbilityId::GODS_REBUKE,
    AbilityId::BULWARK,
    AbilityId::DAUNTLESS,
    AbilityId::ARENA_OF_BLOOD,
];

const ABILITIES: &[AbilityDef] = &[MARS_SPEAR, GODS_REBUKE, BULWARK, DAUNTLESS, ARENA_OF_BLOOD];

const EFFECTS: &[EffectDef] = &[
    debuff(EffectId::MARS_SPEAR_IMPALE.0, "modifier_mars_spear_impale"),
    EffectDef {
        strong_dispellable: true,
        ..debuff(EffectId::MARS_SPEAR_STUN.0, "modifier_mars_spear_stun")
    },
    dispellable_debuff(
        EffectId::MARS_SPEAR_BURN.0,
        "modifier_special_mars_spear_burning_trail_burn",
    ),
    dispellable_debuff(
        EffectId::MARS_GODS_REBUKE_SLOW.0,
        "modifier_mars_gods_rebuke_slow",
    ),
    buff(
        EffectId::MARS_BULWARK_ACTIVE.0,
        "modifier_mars_bulwark_active",
    ),
    buff(EffectId::MARS_DAUNTLESS.0, "modifier_mars_dauntless"),
    buff(
        EffectId::MARS_ARENA_REGEN.0,
        "modifier_mars_arena_of_blood_regen",
    ),
    EffectDef {
        dispellable: true,
        ..buff(
            EffectId::MARS_ARENA_KILL_BUFF.0,
            "modifier_mars_arena_of_blood_scepter_buff",
        )
    },
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::MARS,
        key: data::NPC_DOTA_HERO_MARS.key,
        unit: &MARS,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::DAUNTLESS),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_MARS,
    ability_data: data::ABILITY_ROWS,
};
