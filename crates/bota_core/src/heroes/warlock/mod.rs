//! Warlock (`npc_dota_hero_warlock`), Dota 7.42.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const WARLOCK: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_WARLOCK, 300);

const fn golem_unit(level: usize, scepter: bool) -> UnitDef {
    let hp = data::WARLOCK_RAIN_OF_CHAOS
        .value(if scepter {
            "golem_hp_scepter"
        } else {
            "golem_hp"
        })
        .at(level)
        .int();
    let dmg = data::WARLOCK_RAIN_OF_CHAOS
        .value(if scepter {
            "golem_dmg_scepter"
        } else {
            "golem_dmg"
        })
        .at(level)
        .int();
    let armor = data::WARLOCK_RAIN_OF_CHAOS
        .value("golem_armor")
        .at(level)
        .int();
    let ms = data::WARLOCK_RAIN_OF_CHAOS
        .value("golem_movement_speed")
        .at(level)
        .int();
    let regen = data::WARLOCK_RAIN_OF_CHAOS
        .value("golem_health_regen")
        .at(level)
        .int();
    let bounty = data::WARLOCK_RAIN_OF_CHAOS
        .value("golem_gold_bounty")
        .at(level)
        .int();
    UnitDef {
        kind: UnitKind::CreepNeutral,
        ancient: true,
        max_hp: if hp > 0 { hp } else { 1500 },
        hp_regen: bota_proto::Fixed {
            raw: (regen * bota_proto::Fixed::from_int(1).raw)
                / crate::rules::TICKS_PER_SECOND as i32,
        },
        max_mana: 0,
        damage: if dmg > 0 { dmg } else { 100 },
        damage_spread: 0,
        attack_range: 225,
        acquisition: 600,
        attack_time: 1200,
        attack_speed: 100,
        attack_point: 260,
        attack_backswing: 740,
        armor,
        magic_resist_pct: 33,
        move_speed: ms,
        turn_rate: crate::rules::TURN_RATE_BRADS,
        day_vision: 1800,
        night_vision: 1800,
        collision: crate::rules::HERO_COLLISION,
        bound: crate::rules::HERO_BOUND,
        bounty_gold: GoldRange::exactly(bounty),
        bounty_xp: 98,
        ..crate::unit::BARE_UNIT
    }
}

pub const WARLOCK_GOLEM_UNITS: [UnitDef; 3] = [
    golem_unit(0, false),
    golem_unit(1, false),
    golem_unit(2, false),
];

pub const WARLOCK_GOLEM_SCEPTER_UNITS: [UnitDef; 3] = [
    UnitDef {
        damage: 80,
        ..golem_unit(0, false)
    },
    UnitDef {
        damage: 120,
        ..golem_unit(1, false)
    },
    UnitDef {
        damage: 160,
        ..golem_unit(2, false)
    },
];

pub const WARLOCK_IMP_UNIT: UnitDef = UnitDef {
    kind: UnitKind::CreepNeutral,
    max_hp: 5,
    max_mana: 0,
    damage: 10,
    damage_spread: 1,
    attack_range: 80,
    acquisition: 600,
    attack_time: 1000,
    attack_speed: 100,
    attack_point: 300,
    attack_backswing: 300,
    armor: 1,
    magic_resist_pct: 0,
    move_speed: 297,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 800,
    night_vision: 800,
    collision: crate::rules::MELEE_CREEP_COLLISION,
    bound: crate::rules::MELEE_CREEP_BOUND,
    bounty_gold: GoldRange::exactly(3),
    bounty_xp: 17,
    ..crate::unit::BARE_UNIT
};

pub const FATAL_BONDS: AbilityDef =
    ability_from_data(AbilityId::FATAL_BONDS, &data::WARLOCK_FATAL_BONDS)
        .with_block(BlockTiming::Cast);

pub const SHADOW_WORD: AbilityDef =
    ability_from_data(AbilityId::SHADOW_WORD, &data::WARLOCK_SHADOW_WORD)
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::WARLOCK_SHADOW_WORD.cast_range));

pub const UPHEAVAL: AbilityDef = ability_from_data(AbilityId::UPHEAVAL, &data::WARLOCK_UPHEAVAL);

pub const ELDRITCH_SUMMONING: AbilityDef = ability_from_data(
    AbilityId::ELDRITCH_SUMMONING,
    &data::WARLOCK_ELDRITCH_SUMMONING,
)
.with_granted_at(1);

pub const CHAOTIC_OFFERING: AbilityDef =
    ability_from_data(AbilityId::CHAOTIC_OFFERING, &data::WARLOCK_RAIN_OF_CHAOS);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::WARLOCK,
    key: data::NPC_DOTA_HERO_WARLOCK.key,
    unit: &WARLOCK,
    abilities: &[
        AbilityId::FATAL_BONDS,
        AbilityId::SHADOW_WORD,
        AbilityId::UPHEAVAL,
        AbilityId::ELDRITCH_SUMMONING,
        AbilityId::CHAOTIC_OFFERING,
    ],
    innate: Some(AbilityId::ELDRITCH_SUMMONING),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::FATAL_BONDS.0, "modifier_warlock_fatal_bonds"),
    dispellable_debuff(EffectId::SHADOW_WORD.0, "modifier_warlock_shadow_word"),
    dispellable_debuff(EffectId::UPHEAVAL.0, "modifier_warlock_upheaval"),
    EffectDef {
        dispellable: true,
        ..buff(EffectId::UPHEAVAL_ALLY.0, "modifier_warlock_upheaval_ally")
    },
    buff(
        EffectId::WARLOCK_GOLEM_IMMOLATION.0,
        "modifier_warlock_golem_permanent_immolation",
    ),
    buff(EffectId::WARLOCK_IMP_SPEED.0, "modifier_warlock_imp_speed"),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        FATAL_BONDS,
        SHADOW_WORD,
        UPHEAVAL,
        ELDRITCH_SUMMONING,
        CHAOTIC_OFFERING,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_WARLOCK,
    ability_data: data::ABILITY_ROWS,
};
