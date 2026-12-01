//! Ringmaster (`npc_dota_hero_ringmaster`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting, gathered};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const RINGMASTER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_RINGMASTER, 500);

pub const TAME_THE_BEASTS: AbilityDef = ability_from_data(
    AbilityId::TAME_THE_BEASTS,
    &data::RINGMASTER_TAME_THE_BEASTS,
);

pub const ESCAPE_ACT: AbilityDef =
    ability_from_data(AbilityId::ESCAPE_ACT, &data::RINGMASTER_THE_BOX)
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true));

pub const IMPALEMENT_ARTS: AbilityDef =
    ability_from_data(AbilityId::IMPALEMENT_ARTS, &data::RINGMASTER_IMPALEMENT);

pub const EMPTY_SOUVENIR: AbilityDef =
    ability_from_data(AbilityId::EMPTY_SOUVENIR, &data::RINGMASTER_EMPTY_SOUVENIR)
        .with_hidden(false)
        .with_granted_at(1);

pub const SPOTLIGHT: AbilityDef =
    ability_from_data(AbilityId::SPOTLIGHT, &data::RINGMASTER_SPOTLIGHT)
        .with_shard(true)
        .with_hidden(false);

pub const WHEEL_OF_WONDER: AbilityDef =
    ability_from_data(AbilityId::WHEEL_OF_WONDER, &data::RINGMASTER_WHEEL).with_cast_range(
        CastRange::Value(&data::RINGMASTER_WHEEL_V.ability_cast_range),
    );

pub const TAME_THE_BEASTS_CRACK: AbilityDef = ability_from_data(
    AbilityId::TAME_THE_BEASTS_CRACK,
    &data::RINGMASTER_TAME_THE_BEASTS_CRACK,
)
.with_hidden(false)
.with_immediate(true)
.with_ignores_channel(true);

pub const DARK_CARNIVAL_SOUVENIRS: AbilityDef = ability_from_data(
    AbilityId::DARK_CARNIVAL_SOUVENIRS,
    &data::RINGMASTER_DARK_CARNIVAL_SOUVENIRS,
);

pub const FUNHOUSE_MIRROR: AbilityDef = ability_from_data(
    AbilityId::FUNHOUSE_MIRROR,
    &data::RINGMASTER_FUNHOUSE_MIRROR,
)
.with_hidden(false)
.with_granted_at(1);

pub const STRONGMAN_TONIC: AbilityDef = ability_from_data(
    AbilityId::STRONGMAN_TONIC,
    &data::RINGMASTER_STRONGMAN_TONIC,
)
.with_hidden(false)
.with_granted_at(1)
.with_targets(TargetFilter::of(&[UnitKind::Hero], true));

pub const WHOOPEE_CUSHION: AbilityDef = ability_from_data(
    AbilityId::WHOOPEE_CUSHION,
    &data::RINGMASTER_WHOOPEE_CUSHION,
)
.with_hidden(false)
.with_granted_at(1);

pub const SUMMON_UNICYCLE: AbilityDef = ability_from_data(
    AbilityId::SUMMON_UNICYCLE,
    &data::RINGMASTER_SUMMON_UNICYCLE,
)
.with_hidden(false)
.with_granted_at(1);

pub const ABILITIES: &[AbilityDef] = &[
    TAME_THE_BEASTS,
    ESCAPE_ACT,
    IMPALEMENT_ARTS,
    EMPTY_SOUVENIR,
    SPOTLIGHT,
    WHEEL_OF_WONDER,
    TAME_THE_BEASTS_CRACK,
    DARK_CARNIVAL_SOUVENIRS,
    FUNHOUSE_MIRROR,
    STRONGMAN_TONIC,
    WHOOPEE_CUSHION,
    SUMMON_UNICYCLE,
];

pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::RINGMASTER_WHIP_FEAR.0,
        "modifier_ringmaster_tame_the_beasts_fear",
    ),
    buff(
        EffectId::RINGMASTER_WHIP_CHANNEL.0,
        "modifier_ringmaster_tame_the_beasts",
    ),
    fleeting(
        EffectId::RINGMASTER_ESCAPE_ACT.0,
        "modifier_ringmaster_the_box_buff",
    ),
    dispellable_debuff(
        EffectId::RINGMASTER_IMPALEMENT_BLEED.0,
        "modifier_ringmaster_impalement_bleed",
    ),
    dispellable_debuff(
        EffectId::RINGMASTER_IMPALEMENT_SLOW.0,
        "modifier_ringmaster_impalement_slow",
    ),
    debuff(
        EffectId::RINGMASTER_SPOTLIGHT_DEBUFF.0,
        "modifier_ringmaster_spotlight_debuff",
    ),
    debuff(
        EffectId::RINGMASTER_WHEEL_MESMERIZE.0,
        "modifier_ringmaster_wheel_mesmerize_facing",
    ),
    debuff(
        EffectId::RINGMASTER_WHEEL_SLOW.0,
        "modifier_ringmaster_wheel_debuff",
    ),
    fleeting(
        EffectId::RINGMASTER_STRONGMAN_TONIC.0,
        "modifier_ringmaster_strongman_tonic_buff",
    ),
    debuff(
        EffectId::RINGMASTER_WHOOPEE_CUSHION_SLOW.0,
        "modifier_ringmaster_whoopee_cushion_debuff",
    ),
    buff(
        EffectId::RINGMASTER_UNICYCLE.0,
        "modifier_ringmaster_unicycle_movement",
    ),
    gathered(
        EffectId::RINGMASTER_SOUVENIR_CHARGES.0,
        "modifier_ringmaster_souvenir_charges",
    ),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::RINGMASTER,
    key: "npc_dota_hero_ringmaster",
    unit: &RINGMASTER,
    abilities: &[
        AbilityId::TAME_THE_BEASTS,
        AbilityId::ESCAPE_ACT,
        AbilityId::IMPALEMENT_ARTS,
        AbilityId::EMPTY_SOUVENIR,
        AbilityId::SPOTLIGHT,
        AbilityId::WHEEL_OF_WONDER,
        AbilityId::TAME_THE_BEASTS_CRACK,
        AbilityId::DARK_CARNIVAL_SOUVENIRS,
    ],
    innate: Some(AbilityId::DARK_CARNIVAL_SOUVENIRS),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_RINGMASTER,
    ability_data: data::ABILITY_ROWS,
};
