//! Clinkz (`npc_dota_hero_clinkz`) at Dota 7.42a's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, fleeting};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::unit::BARE_UNIT;
use crate::{AbilityDef, EffectDef, GoldRange, HeroDef, HitCount, UnitDef};

pub const CLINKZ: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_CLINKZ, 600);

/// Immobile Skeleton Archer summoned by Skeleton Walk and Burning Army.
pub static SKELETON_ARCHER_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    max_hp: 8,
    max_mana: 0,
    damage: 10,
    damage_spread: 0,
    attack_range: 600,
    acquisition: 600,
    attack_time: 1600,
    attack_speed: 100,
    attack_point: 300,
    attack_backswing: 500,
    projectile_speed: Some(900),
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 800,
    night_vision: 800,
    collision: 24,
    bound: 24,
    bounty_gold: GoldRange::exactly(20),
    bounty_xp: 20,
    hit_count: Some(HitCount::pips(false)),
    ..BARE_UNIT
};

pub const STRAFE: AbilityDef = ability_from_data(AbilityId::STRAFE, &data::CLINKZ_STRAFE);
pub const SEARING_ARROWS: AbilityDef =
    ability_from_data(AbilityId::SEARING_ARROWS, &data::CLINKZ_SEARING_ARROWS).with_attack_windup();
pub const DEATH_PACT: AbilityDef =
    ability_from_data(AbilityId::DEATH_PACT, &data::CLINKZ_DEATH_PACT);
pub const BURNING_BARRAGE: AbilityDef =
    ability_from_data(AbilityId::BURNING_BARRAGE, &data::CLINKZ_BURNING_BARRAGE)
        .with_shard(true)
        .with_hidden(false);
pub const BURNING_ARMY: AbilityDef =
    ability_from_data(AbilityId::BURNING_ARMY, &data::CLINKZ_BURNING_ARMY)
        .with_aim(bota_proto::Aim::Vector)
        .with_scepter(true)
        .with_hidden(false);
pub const SKELETON_WALK: AbilityDef =
    ability_from_data(AbilityId::SKELETON_WALK, &data::CLINKZ_WIND_WALK);
pub const INFERNAL_SHRED: AbilityDef =
    ability_from_data(AbilityId::INFERNAL_SHRED, &data::CLINKZ_INFERNAL_SHRED);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::CLINKZ,
    key: "npc_dota_hero_clinkz",
    unit: &CLINKZ,
    abilities: &[
        AbilityId::STRAFE,
        AbilityId::SEARING_ARROWS,
        AbilityId::DEATH_PACT,
        AbilityId::BURNING_BARRAGE,
        AbilityId::BURNING_ARMY,
        AbilityId::SKELETON_WALK,
        AbilityId::INFERNAL_SHRED,
    ],
    innate: Some(AbilityId::INFERNAL_SHRED),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    fleeting(EffectId::CLINKZ_STRAFE.0, "modifier_clinkz_strafe"),
    buff(EffectId::CLINKZ_DEATH_PACT.0, "modifier_clinkz_death_pact"),
    buff(EffectId::CLINKZ_WIND_WALK.0, "modifier_clinkz_wind_walk"),
    EffectDef {
        per_source: true,
        ..debuff(
            EffectId::CLINKZ_INFERNAL_SHRED.0,
            "modifier_clinkz_infernal_shred_armor_piercing",
        )
    },
    buff(
        EffectId::CLINKZ_BURNING_BARRAGE.0,
        "modifier_clinkz_burning_barrage",
    ),
    buff(
        EffectId::CLINKZ_BURNING_ARMY.0,
        "modifier_clinkz_burning_army",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        STRAFE,
        SEARING_ARROWS,
        DEATH_PACT,
        BURNING_BARRAGE,
        BURNING_ARMY,
        SKELETON_WALK,
        INFERNAL_SHRED,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_CLINKZ,
    ability_data: data::ABILITY_ROWS,
};
