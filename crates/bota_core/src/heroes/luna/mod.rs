//! Luna (`npc_dota_hero_luna`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::buff;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const LUNA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_LUNA, 540);

pub const LUCENT_BEAM: AbilityDef =
    ability_from_data(AbilityId::LUCENT_BEAM, &data::LUNA_LUCENT_BEAM)
        .with_block(BlockTiming::Cast);

pub const LUNAR_ORBIT: AbilityDef =
    ability_from_data(AbilityId::LUNAR_ORBIT, &data::LUNA_LUNAR_ORBIT);

pub const MOON_GLAIVE: AbilityDef =
    ability_from_data(AbilityId::MOON_GLAIVE, &data::LUNA_MOON_GLAIVE);

pub const LUNAR_BLESSING: AbilityDef =
    ability_from_data(AbilityId::LUNAR_BLESSING, &data::LUNA_LUNAR_BLESSING);

pub const ECLIPSE: AbilityDef = ability_from_data(AbilityId::ECLIPSE, &data::LUNA_ECLIPSE)
    .with_cast_range(CastRange::Value(&data::LUNA_ECLIPSE_V.ability_cast_range));

pub const ABILITIES: &[AbilityDef] = &[
    LUCENT_BEAM,
    LUNAR_ORBIT,
    MOON_GLAIVE,
    LUNAR_BLESSING,
    ECLIPSE,
];

pub const EFFECTS: &[EffectDef] = &[
    buff(EffectId::LUNAR_ORBIT.0, "modifier_luna_moon_glaive_shield"),
    buff(
        EffectId::LUNAR_BLESSING.0,
        "modifier_luna_lunar_blessing_aura",
    ),
    buff(EffectId::ECLIPSE.0, "modifier_luna_eclipse"),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LUNA,
    key: "npc_dota_hero_luna",
    unit: &LUNA,
    abilities: &[
        AbilityId::LUCENT_BEAM,
        AbilityId::LUNAR_ORBIT,
        AbilityId::MOON_GLAIVE,
        AbilityId::LUNAR_BLESSING,
        AbilityId::ECLIPSE,
    ],
    innate: Some(AbilityId::LUNAR_BLESSING),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LUNA,
    ability_data: data::ABILITY_ROWS,
};
