//! Marci (`npc_dota_hero_marci`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::ability::{BlockTiming, TargetFilter};
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef};

pub const MARCI: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_MARCI, 500);

pub const MARCI_DISPOSE: AbilityDef =
    ability_from_data(AbilityId::MARCI_DISPOSE, &data::MARCI_GRAPPLE)
        .with_at_an_enemy(false)
        .with_block(BlockTiming::Cast);

pub const MARCI_REBOUND: AbilityDef =
    ability_from_data(AbilityId::MARCI_REBOUND, &data::MARCI_COMPANION_RUN)
        .with_aim(bota_proto::Aim::Vector)
        .with_at_an_enemy(false)
        .with_targets(TargetFilter::ANY)
        .with_alt_cast(true)
        .with_cast_range(CastRange::Value(
            &data::MARCI_COMPANION_RUN_V.ability_cast_range,
        ));

pub const MARCI_BODYGUARD: AbilityDef =
    ability_from_data(AbilityId::MARCI_BODYGUARD, &data::MARCI_BODYGUARD).with_at_an_enemy(false);

pub const MARCI_SPECIAL_DELIVERY: AbilityDef = ability_from_data(
    AbilityId::MARCI_SPECIAL_DELIVERY,
    &data::MARCI_SPECIAL_DELIVERY,
)
.with_max_level(1)
.with_granted_at(1);

pub const MARCI_UNLEASH: AbilityDef =
    ability_from_data(AbilityId::MARCI_UNLEASH, &data::MARCI_UNLEASH);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::MARCI,
    key: "npc_dota_hero_marci",
    unit: &MARCI,
    abilities: &[
        AbilityId::MARCI_DISPOSE,
        AbilityId::MARCI_REBOUND,
        AbilityId::MARCI_BODYGUARD,
        AbilityId::MARCI_SPECIAL_DELIVERY,
        AbilityId::MARCI_UNLEASH,
    ],
    innate: Some(AbilityId::MARCI_SPECIAL_DELIVERY),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    debuff(
        EffectId::MARCI_DISPOSE_MOTION.0,
        "modifier_marci_grapple_victim_motion",
    ),
    dispellable_debuff(
        EffectId::MARCI_DISPOSE_SLOW.0,
        "modifier_marci_dispose_debuff",
    ),
    buff(
        EffectId::MARCI_REBOUND_SPEED.0,
        "modifier_marci_companion_run_ally_movespeed",
    ),
    buff(EffectId::MARCI_BODYGUARDED.0, "modifier_marci_bodyguarded"),
    EffectDef {
        per_source: true,
        ..buff(
            EffectId::MARCI_BODYGUARD_BARRIER.0,
            "modifier_marci_bodyguard_barrier",
        )
    },
    buff(EffectId::MARCI_UNLEASH.0, "modifier_marci_unleash"),
    buff(
        EffectId::MARCI_UNLEASH_FLURRY.0,
        "modifier_marci_unleash_flurry",
    ),
    buff(
        EffectId::MARCI_UNLEASH_FLURRY_CD.0,
        "modifier_marci_unleash_flurry_cooldown",
    ),
    dispellable_debuff(
        EffectId::MARCI_UNLEASH_PULSE_DEBUFF.0,
        "modifier_marci_unleash_flurry_pulse_debuff",
    ),
    dispellable_debuff(
        EffectId::MARCI_UNLEASH_PULSE_SILENCE.0,
        "modifier_marci_unleash_pulse_silence",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        MARCI_DISPOSE,
        MARCI_REBOUND,
        MARCI_BODYGUARD,
        MARCI_SPECIAL_DELIVERY,
        MARCI_UNLEASH,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_MARCI,
    ability_data: data::ABILITY_ROWS,
};
