//! Weaver (`npc_dota_hero_weaver`): The Swarm, Shukuchi, Geminate Attack,
//! Time Lapse (+ Scepter Ally Time Lapse), and Threads of Fate innate.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, EffectDef, GoldRange, HeroDef, HeroEntry, HitCount, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

pub const WEAVER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_WEAVER, 500);

/// Swarm beetle summon latching onto an enemy unit (destroyable by fixed hero/creep attacks).
pub const SWARM_BEETLE_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 6,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    attack_time: 1000,
    attack_speed: 100,
    attack_point: 300,
    attack_backswing: 300,
    projectile_speed: None,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 321,
    night_vision: 321,
    collision: crate::rules::COURIER_COLLISION,
    bound: crate::rules::COURIER_BOUND,
    bounty_gold: GoldRange { min: 32, max: 34 },
    bounty_xp: 20,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::WEAVER,
    key: data::NPC_DOTA_HERO_WEAVER.key,
    unit: &WEAVER,
    abilities: &[
        AbilityId::THE_SWARM,
        AbilityId::SHUKUCHI,
        AbilityId::GEMINATE_ATTACK,
        AbilityId::TIME_LAPSE_ALLY,
        AbilityId::TIME_LAPSE,
        AbilityId::THREADS_OF_FATE,
    ],
    innate: Some(AbilityId::THREADS_OF_FATE),
    talents: None,
};

pub const THE_SWARM: AbilityDef = ability_from_data(AbilityId::THE_SWARM, &data::WEAVER_THE_SWARM);

pub const SHUKUCHI: AbilityDef = ability_from_data(AbilityId::SHUKUCHI, &data::WEAVER_SHUKUCHI)
    .with_immediate(true)
    .with_ignores_channel(true);

pub const GEMINATE_ATTACK: AbilityDef =
    ability_from_data(AbilityId::GEMINATE_ATTACK, &data::WEAVER_GEMINATE_ATTACK)
        .with_attack_windup();

pub const TIME_LAPSE_ALLY: AbilityDef =
    ability_from_data(AbilityId::TIME_LAPSE_ALLY, &data::WEAVER_TIME_LAPSE_ALLY)
        .with_scepter(true)
        .with_hidden(false)
        .with_ultimate(true)
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true));

pub const TIME_LAPSE: AbilityDef =
    ability_from_data(AbilityId::TIME_LAPSE, &data::WEAVER_TIME_LAPSE);

pub const THREADS_OF_FATE: AbilityDef =
    ability_from_data(AbilityId::THREADS_OF_FATE, &data::WEAVER_THREADS_OF_FATE);

pub const ABILITIES: &[AbilityDef] = &[
    THE_SWARM,
    SHUKUCHI,
    GEMINATE_ATTACK,
    TIME_LAPSE_ALLY,
    TIME_LAPSE,
    THREADS_OF_FATE,
];

pub const EFFECTS: &[EffectDef] = &[
    debuff(
        EffectId::WEAVER_SWARM_DEBUFF.0,
        "modifier_weaver_swarm_debuff",
    ),
    buff(EffectId::WEAVER_SHUKUCHI.0, "modifier_weaver_shukuchi"),
    EffectDef {
        per_source: true,
        ..dispellable_debuff(
            EffectId::SHUKUCHI_GEMINATE_MARK.0,
            "modifier_shukuchi_geminate_attack_mark",
        )
    },
    EffectDef {
        per_source: true,
        ..debuff(
            EffectId::THREADS_OF_FATE_ESTABLISHED.0,
            "modifier_weaver_threads_of_fate_established",
        )
    },
    EffectDef {
        per_source: true,
        ..dispellable_debuff(EffectId::SHUKUCHI_SLOW.0, "modifier_shukuchi_slow")
    },
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_WEAVER,
    ability_data: data::ABILITY_ROWS,
};
