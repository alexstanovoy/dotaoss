//! Earth Spirit (`npc_dota_hero_earth_spirit`), Dota 7.42.

pub mod data;

use bota_proto::{AbilityId, Aim, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const EARTH_SPIRIT: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_EARTH_SPIRIT, 650);

pub const BOULDER_SMASH: AbilityDef =
    ability_from_data(AbilityId::BOULDER_SMASH, &data::EARTH_SPIRIT_BOULDER_SMASH)
        .with_aim(Aim::Point)
        .with_point_or_unit(true)
        .with_targets(TargetFilter::HEROES_AND_BASIC)
        .with_block(BlockTiming::Cast);

pub const ROLLING_BOULDER: AbilityDef = ability_from_data(
    AbilityId::ROLLING_BOULDER,
    &data::EARTH_SPIRIT_ROLLING_BOULDER,
);

pub const GEOMAGNETIC_GRIP: AbilityDef = ability_from_data(
    AbilityId::GEOMAGNETIC_GRIP,
    &data::EARTH_SPIRIT_GEOMAGNETIC_GRIP,
)
.with_aim(Aim::Point)
.with_point_or_unit(true)
.with_targets(TargetFilter::HEROES_AND_BASIC);

pub const STONE_CALLER: AbilityDef =
    ability_from_data(AbilityId::STONE_CALLER, &data::EARTH_SPIRIT_STONE_CALLER).with_granted_at(1);

pub const PETRIFY: AbilityDef = ability_from_data(AbilityId::PETRIFY, &data::EARTH_SPIRIT_PETRIFY)
    .with_scepter(true)
    .with_hidden(false)
    .with_aim(Aim::Point)
    .with_point_or_unit(true)
    .with_targets(TargetFilter::of(&[UnitKind::Hero], true))
    .with_block(BlockTiming::Cast);

pub const MAGNETIZE: AbilityDef =
    ability_from_data(AbilityId::MAGNETIZE, &data::EARTH_SPIRIT_MAGNETIZE);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::EARTH_SPIRIT,
    key: data::NPC_DOTA_HERO_EARTH_SPIRIT.key,
    unit: &EARTH_SPIRIT,
    abilities: &[
        AbilityId::BOULDER_SMASH,
        AbilityId::ROLLING_BOULDER,
        AbilityId::GEOMAGNETIC_GRIP,
        AbilityId::STONE_CALLER,
        AbilityId::PETRIFY,
        AbilityId::MAGNETIZE,
    ],
    innate: Some(AbilityId::STONE_CALLER),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::BOULDER_SMASH_SLOW.0,
        "modifier_earth_spirit_boulder_smash_debuff",
    ),
    buff(
        EffectId::ROLLING_BOULDER_CASTER.0,
        "modifier_earth_spirit_rolling_boulder_caster",
    ),
    dispellable_debuff(
        EffectId::GEOMAGNETIC_GRIP_SILENCE.0,
        "modifier_earth_spirit_geomagnetic_grip_debuff",
    ),
    buff(
        EffectId::STONE_CALLER_BUFF.0,
        "modifier_earth_spirit_stone_caller_buff",
    ),
    EffectDef {
        dispellable: false,
        ..buff(
            EffectId::EARTH_SPIRIT_PETRIFIED.0,
            "modifier_earth_spirit_petrify",
        )
    },
    EffectDef {
        dispellable: false,
        ..dispellable_debuff(
            EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY.0,
            "modifier_earth_spirit_petrify_enemy",
        )
    },
    EffectDef {
        per_source: true,
        ..dispellable_debuff(
            EffectId::EARTH_SPIRIT_MAGNETIZE.0,
            "modifier_earth_spirit_magnetize",
        )
    },
    buff(
        EffectId::EARTH_SPIRIT_MAGNETIZE_SELF.0,
        "modifier_earth_spirit_magnetize_self",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        BOULDER_SMASH,
        ROLLING_BOULDER,
        GEOMAGNETIC_GRIP,
        STONE_CALLER,
        PETRIFY,
        MAGNETIZE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_EARTH_SPIRIT,
    ability_data: data::ABILITY_ROWS,
};
