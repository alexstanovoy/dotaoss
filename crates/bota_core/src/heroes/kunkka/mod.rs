//! Kunkka (`npc_dota_hero_kunkka`): Torrent, Tidebringer, X Marks the Spot / Return,
//! Admiral's Rum (innate), Tidal Wave (Aghanim's Shard), and Ghostship.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

pub const KUNKKA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_KUNKKA, 300);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::KUNKKA,
    key: "npc_dota_hero_kunkka",
    unit: &KUNKKA,
    abilities: &[
        AbilityId::TORRENT,
        AbilityId::TIDEBRINGER,
        AbilityId::X_MARKS_THE_SPOT,
        AbilityId::ADMIRALS_RUM,
        AbilityId::TIDAL_WAVE,
        AbilityId::GHOSTSHIP,
        AbilityId::KUNKKA_RETURN,
    ],
    innate: Some(AbilityId::ADMIRALS_RUM),
    talents: None,
};

pub const TORRENT: AbilityDef = ability_from_data(AbilityId::TORRENT, &data::KUNKKA_TORRENT);

pub const TIDEBRINGER: AbilityDef =
    ability_from_data(AbilityId::TIDEBRINGER, &data::KUNKKA_TIDEBRINGER);

pub const X_MARKS_THE_SPOT: AbilityDef =
    ability_from_data(AbilityId::X_MARKS_THE_SPOT, &data::KUNKKA_X_MARKS_THE_SPOT)
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true))
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::KUNKKA_X_MARKS_THE_SPOT.cast_range));

pub const ADMIRALS_RUM: AbilityDef =
    ability_from_data(AbilityId::ADMIRALS_RUM, &data::KUNKKA_ADMIRALS_RUM).with_hidden(false);

pub const TIDAL_WAVE: AbilityDef =
    ability_from_data(AbilityId::TIDAL_WAVE, &data::KUNKKA_TIDAL_WAVE)
        .with_hidden(false)
        .with_shard(true);

pub const GHOSTSHIP: AbilityDef = ability_from_data(AbilityId::GHOSTSHIP, &data::KUNKKA_GHOSTSHIP);

pub const KUNKKA_RETURN: AbilityDef =
    ability_from_data(AbilityId::KUNKKA_RETURN, &data::KUNKKA_RETURN)
        .with_hidden(false)
        .with_ignores_channel(true);

pub const ABILITIES: &[AbilityDef] = &[
    TORRENT,
    TIDEBRINGER,
    X_MARKS_THE_SPOT,
    ADMIRALS_RUM,
    TIDAL_WAVE,
    GHOSTSHIP,
    KUNKKA_RETURN,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..debuff(EffectId::TORRENT_STUN.0, "modifier_kunkka_torrent")
    },
    dispellable_debuff(EffectId::TORRENT_SLOW.0, "modifier_kunkka_torrent_slow"),
    dispellable_debuff(
        EffectId::TIDEBRINGER_SLOW.0,
        "modifier_kunkka_tidebringer_slow",
    ),
    debuff(
        EffectId::TIDEBRINGER_ARMOR_PIERCE.0,
        "modifier_kunkka_tidebringer_armor_pierce",
    ),
    debuff(
        EffectId::X_MARKS_THE_SPOT.0,
        "modifier_kunkka_x_marks_the_spot",
    ),
    buff(
        EffectId::GHOSTSHIP_RUM_ABSORB.0,
        "modifier_kunkka_ghost_ship_damage_absorb",
    ),
    debuff(
        EffectId::GHOSTSHIP_RUM_DELAY.0,
        "modifier_kunkka_ghost_ship_damage_delay",
    ),
    EffectDef {
        strong_dispellable: true,
        ..debuff(
            EffectId::TIDAL_WAVE_KNOCKBACK.0,
            "modifier_kunkka_tidal_wave_knockback",
        )
    },
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_KUNKKA,
    ability_data: data::ABILITY_ROWS,
};
