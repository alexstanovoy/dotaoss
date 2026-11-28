//! Zeus (`npc_dota_hero_zuus`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff, fleeting, gathered};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, HitCount, OBSERVER_WARD,
    QUARTERS_A_PIP, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const ZUUS_ARC_LIGHTNING: &AbilityData = &data::ZUUS_ARC_LIGHTNING;
pub const ZUUS_LIGHTNING_BOLT: &AbilityData = &data::ZUUS_LIGHTNING_BOLT;
pub const ZUUS_HEAVENLY_JUMP: &AbilityData = &data::ZUUS_HEAVENLY_JUMP;
pub const ZUUS_CLOUD: &AbilityData = &data::ZUUS_CLOUD;
pub const ZUUS_LIGHTNING_HANDS: &AbilityData = &data::ZUUS_LIGHTNING_HANDS;
pub const ZUUS_THUNDERGODS_WRATH: &AbilityData = &data::ZUUS_THUNDERGODS_WRATH;
pub const ZUUS_STATIC_FIELD: &AbilityData = &data::ZUUS_STATIC_FIELD;

/// Zeus: ranged intelligence hero at Dota 7.42's numbers (attack backswing 0.55s).
pub const ZEUS: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_ZUUS, 550);

/// Scepter Nimbus storm cloud unit (`8` ranged hero hits / `4` melee hero hits / `16` creep hits).
pub const NIMBUS_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 8 * QUARTERS_A_PIP,
    hit_count: Some(HitCount::hits(4, 8, 16)),
    hides: false,
    day_vision: 450,
    night_vision: 450,
    bounty_gold: GoldRange::exactly(125),
    bounty_xp: 125,
    ..OBSERVER_WARD
};

pub const ARC_LIGHTNING: AbilityDef =
    ability_from_data(AbilityId::ARC_LIGHTNING, &data::ZUUS_ARC_LIGHTNING)
        .with_block(BlockTiming::Cast);

pub const LIGHTNING_BOLT: AbilityDef =
    ability_from_data(AbilityId::LIGHTNING_BOLT, &data::ZUUS_LIGHTNING_BOLT)
        .with_cast_range(CastRange::EddaLevels(data::ZUUS_LIGHTNING_BOLT.cast_range));

pub const HEAVENLY_JUMP: AbilityDef =
    ability_from_data(AbilityId::HEAVENLY_JUMP, &data::ZUUS_HEAVENLY_JUMP);

pub const NIMBUS: AbilityDef = ability_from_data(AbilityId::NIMBUS, &data::ZUUS_CLOUD)
    .with_scepter(true)
    .with_hidden(false)
    .with_range(25_000);

pub const LIGHTNING_HANDS: AbilityDef =
    ability_from_data(AbilityId::LIGHTNING_HANDS, &data::ZUUS_LIGHTNING_HANDS)
        .with_shard(true)
        .with_hidden(false)
        .with_immediate(true)
        .with_ignores_channel(true)
        .with_procs_magic_stick(false);

pub const THUNDERGODS_WRATH: AbilityDef =
    ability_from_data(AbilityId::THUNDERGODS_WRATH, &data::ZUUS_THUNDERGODS_WRATH);

pub const STATIC_FIELD: AbilityDef =
    ability_from_data(AbilityId::STATIC_FIELD, &data::ZUUS_STATIC_FIELD);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ZEUS,
    key: data::NPC_DOTA_HERO_ZUUS.key,
    unit: &ZEUS,
    abilities: &[
        AbilityId::ARC_LIGHTNING,
        AbilityId::LIGHTNING_BOLT,
        AbilityId::HEAVENLY_JUMP,
        AbilityId::NIMBUS,
        AbilityId::LIGHTNING_HANDS,
        AbilityId::THUNDERGODS_WRATH,
    ],
    innate: Some(AbilityId::STATIC_FIELD),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    fleeting(
        EffectId::ZEUS_HEAVENLY_JUMP.0,
        "modifier_zuus_heavenly_jump",
    ),
    dispellable_debuff(
        EffectId::ZEUS_STATIC_FIELD_SLOW.0,
        "modifier_zuus_static_field_slow",
    ),
    gathered(
        EffectId::ZEUS_LIGHTNING_HANDS.0,
        "modifier_zuus_lightning_hands",
    ),
    buff(EffectId::ZEUS_CLOUD.0, "modifier_zuus_cloud"),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ARC_LIGHTNING,
        LIGHTNING_BOLT,
        HEAVENLY_JUMP,
        NIMBUS,
        LIGHTNING_HANDS,
        THUNDERGODS_WRATH,
        STATIC_FIELD,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ZUUS,
    ability_data: data::ABILITY_ROWS,
};
