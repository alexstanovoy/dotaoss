//! Ursa (`npc_dota_hero_ursa`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const URSA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_URSA, 300);

pub const EARTHSHOCK: AbilityDef =
    ability_from_data(AbilityId::EARTHSHOCK, &data::URSA_EARTHSHOCK).with_root_disables(true);

pub const OVERPOWER: AbilityDef = ability_from_data(AbilityId::OVERPOWER, &data::URSA_OVERPOWER);

pub const FURY_SWIPES: AbilityDef =
    ability_from_data(AbilityId::FURY_SWIPES, &data::URSA_FURY_SWIPES);

pub const MAUL: AbilityDef = ability_from_data(AbilityId::MAUL, &data::URSA_MAUL);

pub const URSA_ENRAGE: AbilityDef = ability_from_data(AbilityId::URSA_ENRAGE, &data::URSA_ENRAGE);

pub const ABILITIES: &[AbilityDef] = &[EARTHSHOCK, OVERPOWER, FURY_SWIPES, MAUL, URSA_ENRAGE];

pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::EARTHSHOCK_SLOW.0, "modifier_ursa_earthshock"),
    buff(EffectId::EARTHSHOCK_MOVE.0, "modifier_ursa_earthshock_move"),
    fleeting(EffectId::OVERPOWER.0, "modifier_ursa_overpower"),
    debuff(
        EffectId::FURY_SWIPES.0,
        "modifier_ursa_fury_swipes_damage_increase",
    ),
    buff(EffectId::URSA_ENRAGE.0, "modifier_ursa_enrage"),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::URSA,
    key: "npc_dota_hero_ursa",
    unit: &URSA,
    abilities: &[
        AbilityId::EARTHSHOCK,
        AbilityId::OVERPOWER,
        AbilityId::FURY_SWIPES,
        AbilityId::MAUL,
        AbilityId::URSA_ENRAGE,
    ],
    innate: Some(AbilityId::MAUL),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_URSA,
    ability_data: data::ABILITY_ROWS,
};
