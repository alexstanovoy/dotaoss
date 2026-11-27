//! Grimstroke (`npc_dota_hero_grimstroke`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::ability::BlockTiming;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::unit::BARE_UNIT;
use crate::{AbilityDef, EffectDef, GoldRange, HeroDef, HitCount, UnitDef};

pub const GRIMSTROKE: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_GRIMSTROKE, 500);

/// Grimstroke's Phantom's Embrace summon (`npc_dota_grimstroke_ink_creature`).
pub const PHANTOM_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 12,
    move_speed: 1150,
    day_vision: 200,
    night_vision: 200,
    collision: 16,
    bound: 24,
    bounty_gold: GoldRange::exactly(10),
    bounty_xp: 10,
    hit_count: Some(HitCount::pips(false)),
    ..BARE_UNIT
};

pub const STROKE_OF_FATE: AbilityDef =
    ability_from_data(AbilityId::STROKE_OF_FATE, &data::GRIMSTROKE_DARK_ARTISTRY).with_cast_range(
        CastRange::Value(&data::GRIMSTROKE_DARK_ARTISTRY_V.ability_cast_range),
    );

pub const PHANTOMS_EMBRACE: AbilityDef =
    ability_from_data(AbilityId::PHANTOMS_EMBRACE, &data::GRIMSTROKE_INK_CREATURE)
        .with_block(BlockTiming::Cast);

pub const INK_SWELL: AbilityDef =
    ability_from_data(AbilityId::INK_SWELL, &data::GRIMSTROKE_SPIRIT_WALK)
        .with_at_an_enemy(false)
        .with_cast_range(CastRange::Levels(data::GRIMSTROKE_SPIRIT_WALK.cast_range));

pub const DARK_PORTRAIT: AbilityDef =
    ability_from_data(AbilityId::DARK_PORTRAIT, &data::GRIMSTROKE_DARK_PORTRAIT)
        .with_scepter(true)
        .with_hidden(false)
        .with_block(BlockTiming::Cast);

pub const SOULBIND: AbilityDef =
    ability_from_data(AbilityId::SOULBIND, &data::GRIMSTROKE_SOUL_CHAIN)
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::GRIMSTROKE_SOUL_CHAIN.cast_range));

pub const INK_TRAIL: AbilityDef =
    ability_from_data(AbilityId::INK_TRAIL, &data::GRIMSTROKE_INK_TRAIL)
        .with_max_level(1)
        .with_granted_at(1);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::GRIMSTROKE,
    key: "npc_dota_hero_grimstroke",
    unit: &GRIMSTROKE,
    abilities: &[
        AbilityId::STROKE_OF_FATE,
        AbilityId::PHANTOMS_EMBRACE,
        AbilityId::INK_SWELL,
        AbilityId::DARK_PORTRAIT,
        AbilityId::SOULBIND,
        AbilityId::INK_TRAIL,
    ],
    innate: Some(AbilityId::INK_TRAIL),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::STROKE_OF_FATE_SLOW.0,
        "modifier_grimstroke_dark_artistry_slow",
    ),
    debuff(
        EffectId::PHANTOMS_EMBRACE_DEBUFF.0,
        "modifier_grimstroke_ink_creature_debuff",
    ),
    buff(
        EffectId::INK_SWELL_BUFF.0,
        "modifier_grimstroke_spirit_walk_buff",
    ),
    buff(
        EffectId::DARK_PORTRAIT_BUFF.0,
        "modifier_grimstroke_dark_portrait_buff",
    ),
    debuff(EffectId::SOULBIND.0, "modifier_grimstroke_soul_chain"),
    EffectDef {
        per_source: true,
        ..dispellable_debuff(
            EffectId::INK_TRAIL_DEBUFF.0,
            "modifier_grimstroke_ink_trail_debuff",
        )
    },
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        STROKE_OF_FATE,
        PHANTOMS_EMBRACE,
        INK_SWELL,
        DARK_PORTRAIT,
        SOULBIND,
        INK_TRAIL,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_GRIMSTROKE,
    ability_data: data::ABILITY_ROWS,
};
