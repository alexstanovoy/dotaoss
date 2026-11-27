//! Timbersaw (`npc_dota_hero_shredder`): Whirling Death, Timber Chain, Reactive Armor,
//! Flamethrower (Aghanim's Shard), Chakram / Return Chakram, and Exposure Therapy (innate).

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const SHREDDER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_SHREDDER, 640);

pub const WHIRLING_DEATH: AbilityDef =
    ability_from_data(AbilityId::WHIRLING_DEATH, &data::SHREDDER_WHIRLING_DEATH);

pub const TIMBER_CHAIN: AbilityDef =
    ability_from_data(AbilityId::TIMBER_CHAIN, &data::SHREDDER_TIMBER_CHAIN).with_cast_range(
        CastRange::Value(&data::SHREDDER_TIMBER_CHAIN_V.ability_cast_range),
    );

pub const REACTIVE_ARMOR: AbilityDef = AbilityDef {
    passive: false,
    ..ability_from_data(AbilityId::REACTIVE_ARMOR, &data::SHREDDER_REACTIVE_ARMOR)
};

pub const FLAMETHROWER: AbilityDef =
    ability_from_data(AbilityId::FLAMETHROWER, &data::SHREDDER_FLAMETHROWER)
        .with_hidden(false)
        .with_shard(true);

pub const CHAKRAM: AbilityDef = ability_from_data(AbilityId::CHAKRAM, &data::SHREDDER_CHAKRAM);

pub const RETURN_CHAKRAM: AbilityDef =
    ability_from_data(AbilityId::RETURN_CHAKRAM, &data::SHREDDER_RETURN_CHAKRAM)
        .with_hidden(false)
        .with_ultimate(true)
        .with_immediate(true)
        .with_ignores_channel(true);

pub const EXPOSURE_THERAPY: AbilityDef = ability_from_data(
    AbilityId::EXPOSURE_THERAPY,
    &data::SHREDDER_EXPOSURE_THERAPY,
);

pub const ABILITIES: &[AbilityDef] = &[
    WHIRLING_DEATH,
    TIMBER_CHAIN,
    REACTIVE_ARMOR,
    FLAMETHROWER,
    CHAKRAM,
    RETURN_CHAKRAM,
    EXPOSURE_THERAPY,
];

pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::WHIRLING_DEATH_DEBUFF.0,
        "modifier_shredder_whirling_death_debuff",
    ),
    buff(EffectId::TIMBER_CHAIN.0, "modifier_shredder_timber_chain"),
    buff(
        EffectId::REACTIVE_ARMOR_STACK.0,
        "modifier_shredder_reactive_armor_stack",
    ),
    buff(
        EffectId::REACTIVE_ARMOR_BOMB.0,
        "modifier_shredder_reactive_armor_bomb",
    ),
    buff(EffectId::FLAMETHROWER.0, "modifier_shredder_flamethrower"),
    dispellable_debuff(
        EffectId::FLAMETHROWER_DAMAGE.0,
        "modifier_shredder_flamethrower_damage",
    ),
    buff(
        EffectId::CHAKRAM_DISARM.0,
        "modifier_shredder_chakram_disarm",
    ),
    debuff(
        EffectId::CHAKRAM_DEBUFF.0,
        "modifier_shredder_chakram_debuff",
    ),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SHREDDER,
    key: "npc_dota_hero_shredder",
    unit: &SHREDDER,
    abilities: &[
        AbilityId::WHIRLING_DEATH,
        AbilityId::TIMBER_CHAIN,
        AbilityId::REACTIVE_ARMOR,
        AbilityId::FLAMETHROWER,
        AbilityId::CHAKRAM,
        AbilityId::RETURN_CHAKRAM,
        AbilityId::EXPOSURE_THERAPY,
    ],
    innate: Some(AbilityId::EXPOSURE_THERAPY),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SHREDDER,
    ability_data: data::ABILITY_ROWS,
};
