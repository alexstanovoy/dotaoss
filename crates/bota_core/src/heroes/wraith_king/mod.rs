//! Wraith King (`npc_dota_hero_skeleton_king`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef,
    ability_from_data, unit_from_hero_data,
};

pub const HELLFIRE_BLAST_DATA: &AbilityData = &data::SKELETON_KING_HELLFIRE_BLAST;
pub const BONE_GUARD_DATA: &AbilityData = &data::SKELETON_KING_BONE_GUARD;
pub const MORTAL_STRIKE_DATA: &AbilityData = &data::SKELETON_KING_MORTAL_STRIKE;
pub const VAMPIRIC_SPIRIT_DATA: &AbilityData = &data::SKELETON_KING_VAMPIRIC_SPIRIT;
pub const REINCARNATION_DATA: &AbilityData = &data::SKELETON_KING_REINCARNATION;

pub const WRAITH_KING: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_SKELETON_KING, 440);

pub const SKELETON_WARRIOR_UNIT: UnitDef = UnitDef {
    kind: UnitKind::CreepNeutral,
    max_hp: 175,
    max_mana: 0,
    damage: 29,
    damage_spread: 5,
    attack_range: 115,
    acquisition: 600,
    attack_time: 1200,
    attack_speed: 100,
    attack_point: 560,
    attack_backswing: 440,
    armor: 2,
    magic_resist_pct: 50,
    move_speed: 350,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 800,
    night_vision: 600,
    collision: crate::rules::MELEE_CREEP_COLLISION,
    bound: crate::rules::MELEE_CREEP_BOUND,
    bounty_gold: GoldRange::exactly(5),
    bounty_xp: 5,
    ..crate::unit::BARE_UNIT
};

pub const WRAITHFIRE_BLAST: AbilityDef = ability_from_data(
    AbilityId::WRAITHFIRE_BLAST,
    &data::SKELETON_KING_HELLFIRE_BLAST,
)
.with_block(BlockTiming::Impact);

pub const BONE_GUARD: AbilityDef =
    ability_from_data(AbilityId::BONE_GUARD, &data::SKELETON_KING_BONE_GUARD);

pub const MORTAL_STRIKE: AbilityDef =
    ability_from_data(AbilityId::MORTAL_STRIKE, &data::SKELETON_KING_MORTAL_STRIKE);

pub const VAMPIRIC_SPIRIT: AbilityDef = ability_from_data(
    AbilityId::VAMPIRIC_SPIRIT,
    &data::SKELETON_KING_VAMPIRIC_SPIRIT,
);

pub const REINCARNATION: AbilityDef =
    ability_from_data(AbilityId::REINCARNATION, &data::SKELETON_KING_REINCARNATION).with_range(600);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::WRAITHFIRE_BLAST,
    AbilityId::BONE_GUARD,
    AbilityId::MORTAL_STRIKE,
    AbilityId::VAMPIRIC_SPIRIT,
    AbilityId::REINCARNATION,
];

const ABILITIES: &[AbilityDef] = &[
    WRAITHFIRE_BLAST,
    BONE_GUARD,
    MORTAL_STRIKE,
    VAMPIRIC_SPIRIT,
    REINCARNATION,
];

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::WRAITHFIRE_BLAST_DOT.0,
        "modifier_skeleton_king_hellfire_blast",
    ),
    gathered(EffectId::BONE_GUARD.0, "modifier_skeleton_king_bone_guard"),
    buff(
        EffectId::BONE_GUARD_SUMMON.0,
        "modifier_skeleton_king_bone_guard_summon",
    ),
    EffectDef {
        dispellable: true,
        ..buff(
            EffectId::WRAITHFIRE_BLAST_SKELETON_BUFF.0,
            "modifier_skeleton_king_hellfire_blast_skeleton_buff",
        )
    },
    EffectDef {
        ignore_status_resistance: true,
        ..dispellable_debuff(
            EffectId::MORTAL_STRIKE_CURSE.0,
            "modifier_skeleton_king_curse",
        )
    },
    dispellable_debuff(
        EffectId::REINCARNATE_SLOW.0,
        "modifier_skeleton_king_reincarnate_slow",
    ),
    buff(
        EffectId::WRAITH_DELAY.0,
        "modifier_skeleton_king_reincarnation_scepter_active",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::WRAITH_KING,
        key: data::NPC_DOTA_HERO_SKELETON_KING.key,
        unit: &WRAITH_KING,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::VAMPIRIC_SPIRIT),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SKELETON_KING,
    ability_data: data::ABILITY_ROWS,
};
