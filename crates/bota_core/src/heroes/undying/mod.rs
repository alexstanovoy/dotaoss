//! Undying (`npc_dota_hero_undying`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::ability::{BlockTiming, TargetFilter};
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::unit::BARE_UNIT;
use crate::{AbilityDef, EffectDef, GoldRange, HeroDef, HitCount, UnitDef};

pub const UNDYING: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_UNDYING, 300);

/// Undying's Tombstone summon (`npc_dota_unit_tombstone1`..`4`).
pub static TOMBSTONE_UNIT: UnitDef = UnitDef {
    facing_class: Some(crate::UnitFacingClass::Tombstone),
    kind: UnitKind::Ward,
    max_hp: 20,
    day_vision: 1800,
    night_vision: 1800,
    collision: 24,
    bound: 24,
    bounty_gold: GoldRange::exactly(125),
    bounty_xp: 125,
    hit_count: Some(HitCount::pips(false)),
    ..BARE_UNIT
};

/// Undying's Tombstone Zombie (`npc_dota_unit_undying_zombie`).
pub static TOMBSTONE_ZOMBIE_UNIT: UnitDef = UnitDef {
    kind: UnitKind::CreepNeutral,
    max_hp: 4,
    damage: 34,
    damage_spread: 0,
    attack_range: 115,
    acquisition: 800,
    attack_time: 1600,
    attack_speed: 100,
    attack_point: 300,
    attack_backswing: 300,
    armor: 0,
    magic_resist_pct: 100,
    move_speed: 375,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 800,
    night_vision: 800,
    collision: 8,
    bound: 16,
    bounty_gold: GoldRange::ZERO,
    bounty_xp: 0,
    spell_immune: true,
    hit_count: Some(HitCount::pips(false)),
    ..BARE_UNIT
};

pub const DECAY: AbilityDef = ability_from_data(AbilityId::DECAY, &data::UNDYING_DECAY);
pub const SOUL_RIP: AbilityDef = ability_from_data(AbilityId::SOUL_RIP, &data::UNDYING_SOUL_RIP)
    .with_at_an_enemy(false)
    .with_targets(TargetFilter::ANY);
pub const TOMBSTONE: AbilityDef = ability_from_data(AbilityId::TOMBSTONE, &data::UNDYING_TOMBSTONE)
    .with_point_or_unit(true)
    .with_at_an_enemy(false)
    .with_targets(TargetFilter::of(&[UnitKind::Hero], true));
pub const UNDYING_BITE: AbilityDef =
    ability_from_data(AbilityId::UNDYING_BITE, &data::UNDYING_BITE)
        .with_block(BlockTiming::Cast)
        .with_shard(true)
        .with_hidden(false);
pub const CEASELESS_DIRGE: AbilityDef =
    ability_from_data(AbilityId::CEASELESS_DIRGE, &data::UNDYING_CEASELESS_DIRGE);
pub const FLESH_GOLEM: AbilityDef =
    ability_from_data(AbilityId::FLESH_GOLEM, &data::UNDYING_FLESH_GOLEM);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::UNDYING,
    key: "npc_dota_hero_undying",
    unit: &UNDYING,
    abilities: &[
        AbilityId::DECAY,
        AbilityId::SOUL_RIP,
        AbilityId::TOMBSTONE,
        AbilityId::UNDYING_BITE,
        AbilityId::CEASELESS_DIRGE,
        AbilityId::FLESH_GOLEM,
    ],
    innate: Some(AbilityId::CEASELESS_DIRGE),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    debuff(
        EffectId::DECAY_DEBUFF.0,
        "modifier_undying_decay_debuff_counter",
    ),
    buff(
        EffectId::DECAY_BUFF.0,
        "modifier_undying_decay_buff_counter",
    ),
    dispellable_debuff(
        EffectId::TOMBSTONE_ZOMBIE_DEATHLUST.0,
        "modifier_undying_tombstone_zombie_modifier",
    ),
    buff(
        EffectId::TOMBSTONE_BUNKER.0,
        "modifier_undying_tombstone_bunker_friendly",
    ),
    debuff(
        EffectId::TOMBSTONE_BUNKER_CD.0,
        "modifier_undying_tombstone_bunker_cooldown",
    ),
    buff(EffectId::FLESH_GOLEM.0, "modifier_undying_flesh_golem"),
    dispellable_debuff(
        EffectId::FLESH_GOLEM_PLAGUE.0,
        "modifier_undying_flesh_golem_slow",
    ),
    buff(
        EffectId::CEASELESS_DIRGE_BUFF.0,
        "modifier_undying_ceaseless_dirge_buff",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        DECAY,
        SOUL_RIP,
        TOMBSTONE,
        UNDYING_BITE,
        CEASELESS_DIRGE,
        FLESH_GOLEM,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_UNDYING,
    ability_data: data::ABILITY_ROWS,
};
