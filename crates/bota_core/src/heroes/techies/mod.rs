//! Techies (`npc_dota_hero_techies`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, Aim, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, EffectDef, GoldRange, HeroDef, HitCount, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const TECHIES: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_TECHIES, 500);

/// Invisible destroyable Proximity Mine (1 attack to destroy).
pub const PROXIMITY_MINE_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 1,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 64,
    night_vision: 64,
    collision: 0,
    bound: crate::rules::COURIER_BOUND,
    bounty_gold: GoldRange { min: 25, max: 25 },
    bounty_xp: 0,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

/// Destroyable Shard Mutually Assured Destruction barrel (3 hero-attack pips).
pub const MAD_BARREL_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 3,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 400,
    night_vision: 400,
    collision: 0,
    bound: crate::rules::COURIER_BOUND,
    bounty_gold: GoldRange { min: 0, max: 0 },
    bounty_xp: 0,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

pub const STICKY_BOMB: AbilityDef =
    ability_from_data(AbilityId::STICKY_BOMB, &data::TECHIES_STICKY_BOMB);

pub const REACTIVE_TAZER: AbilityDef =
    ability_from_data(AbilityId::REACTIVE_TAZER, &data::TECHIES_REACTIVE_TAZER);

pub const BLAST_OFF: AbilityDef = ability_from_data(AbilityId::BLAST_OFF, &data::TECHIES_SUICIDE);

pub const MINEFIELD_SIGN: AbilityDef =
    ability_from_data(AbilityId::MINEFIELD_SIGN, &data::TECHIES_MINEFIELD_SIGN)
        .with_scepter(true)
        .with_hidden(false);

pub const PROXIMITY_MINES: AbilityDef =
    ability_from_data(AbilityId::PROXIMITY_MINES, &data::TECHIES_LAND_MINES);

pub const REACTIVE_TAZER_STOP: AbilityDef = ability_from_data(
    AbilityId::REACTIVE_TAZER_STOP,
    &data::TECHIES_REACTIVE_TAZER_STOP,
)
.with_hidden(false);

pub const FOCUSED_DETONATE: AbilityDef =
    ability_from_data(AbilityId::FOCUSED_DETONATE, &data::TECHIES_FOCUSED_DETONATE)
        .with_shard(true)
        .with_hidden(false);

pub const MUTUALLY_ASSURED_DESTRUCTION: AbilityDef = AbilityDef {
    passive: false,
    hidden: false,
    aim: Aim::Point,
    ..ability_from_data(
        AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
        &data::TECHIES_MUTUALLY_ASSURED_DESTRUCTION,
    )
};

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::STICKY_BOMB,
    AbilityId::REACTIVE_TAZER,
    AbilityId::BLAST_OFF,
    AbilityId::MINEFIELD_SIGN,
    AbilityId::PROXIMITY_MINES,
    AbilityId::REACTIVE_TAZER_STOP,
    AbilityId::FOCUSED_DETONATE,
    AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
];

const ABILITIES: &[AbilityDef] = &[
    STICKY_BOMB,
    REACTIVE_TAZER,
    BLAST_OFF,
    MINEFIELD_SIGN,
    PROXIMITY_MINES,
    REACTIVE_TAZER_STOP,
    FOCUSED_DETONATE,
    MUTUALLY_ASSURED_DESTRUCTION,
];

const EFFECTS: &[EffectDef] = &[
    debuff(
        EffectId::STICKY_BOMB_SLOW.0,
        "modifier_techies_sticky_bomb_slow",
    ),
    debuff(
        EffectId::STICKY_BOMB_SLOW_SECONDARY.0,
        "modifier_techies_sticky_bomb_slow_secondary",
    ),
    EffectDef {
        per_source: true,
        ..buff(
            EffectId::REACTIVE_TAZER.0,
            "modifier_techies_reactive_tazer",
        )
    },
    debuff(
        EffectId::REACTIVE_TAZER_DISARMED.0,
        "modifier_techies_reactive_tazer_disarmed",
    ),
    buff(EffectId::BLAST_OFF_LEAP.0, "modifier_techies_suicide_leap"),
    buff(EffectId::PROXIMITY_MINE.0, "modifier_techies_land_mine"),
    debuff(
        EffectId::PROXIMITY_MINE_BURN.0,
        "modifier_techies_land_mine_burn",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::TECHIES,
        key: data::NPC_DOTA_HERO_TECHIES.key,
        unit: &TECHIES,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::MUTUALLY_ASSURED_DESTRUCTION),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_TECHIES,
    ability_data: data::ABILITY_ROWS,
};
