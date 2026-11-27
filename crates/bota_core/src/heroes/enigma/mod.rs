//! Enigma (`npc_dota_hero_enigma`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const ENIGMA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_ENIGMA, 770);

/// Ranged Eidolon summoned by Demonic Summoning (and Shard Malefice).
pub const EIDOLON_UNIT: UnitDef = UnitDef {
    kind: UnitKind::CreepNeutral,
    max_hp: 180,
    max_mana: 0,
    damage: 15,
    damage_spread: 3,
    attack_range: 380,
    acquisition: 600,
    attack_time: 1500,
    attack_speed: 100,
    attack_point: 400,
    attack_backswing: 400,
    projectile_speed: Some(900),
    armor: 2,
    magic_resist_pct: 30,
    move_speed: 280,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 1200,
    night_vision: 800,
    collision: crate::rules::MELEE_CREEP_COLLISION,
    bound: crate::rules::MELEE_CREEP_BOUND,
    bounty_gold: GoldRange { min: 17, max: 20 },
    bounty_xp: 10,
    ..crate::unit::BARE_UNIT
};

pub const MALEFICE: AbilityDef = ability_from_data(AbilityId::MALEFICE, &data::ENIGMA_MALEFICE)
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(data::ENIGMA_MALEFICE.cast_range));

/// Flat `AbilityHealthCost` by level.
pub const DEMONIC_CONVERSION_HEALTH_COST: [i32; 4] = [75, 100, 125, 150];

/// `vision_cone` from Event Horizon, kept in hundred-thousandths for its angular cutoff.
pub const EVENT_HORIZON_VISION_CONE: i128 = 8_715;

pub const DEMONIC_CONVERSION: AbilityDef = ability_from_data(
    AbilityId::DEMONIC_CONVERSION,
    &data::ENIGMA_DEMONIC_CONVERSION,
);

pub const MIDNIGHT_PULSE: AbilityDef =
    ability_from_data(AbilityId::MIDNIGHT_PULSE, &data::ENIGMA_MIDNIGHT_PULSE);

pub const BLACK_HOLE: AbilityDef =
    ability_from_data(AbilityId::BLACK_HOLE, &data::ENIGMA_BLACK_HOLE);

pub const EVENT_HORIZON: AbilityDef =
    ability_from_data(AbilityId::EVENT_HORIZON, &data::ENIGMA_EVENT_HORIZON);

// Hidden innate MUST be placed at the tail after shown active/ultimate abilities.
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::MALEFICE,
    AbilityId::DEMONIC_CONVERSION,
    AbilityId::MIDNIGHT_PULSE,
    AbilityId::BLACK_HOLE,
    AbilityId::EVENT_HORIZON,
];

const ABILITIES: &[AbilityDef] = &[
    MALEFICE,
    DEMONIC_CONVERSION,
    MIDNIGHT_PULSE,
    BLACK_HOLE,
    EVENT_HORIZON,
];

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::ENIGMA_MALEFICE.0, "modifier_enigma_malefice"),
    buff(EffectId::ENIGMA_EIDOLON.0, "modifier_demonic_conversion"),
    debuff(
        EffectId::ENIGMA_MIDNIGHT_PULSE.0,
        "modifier_enigma_midnight_pulse_damage",
    ),
    debuff(
        EffectId::ENIGMA_EVENT_HORIZON.0,
        "modifier_enigma_event_horizon_aura_effect",
    ),
    debuff(
        EffectId::ENIGMA_BLACK_HOLE.0,
        "modifier_enigma_black_hole_pull",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::ENIGMA,
        key: data::NPC_DOTA_HERO_ENIGMA.key,
        unit: &ENIGMA,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::EVENT_HORIZON),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ENIGMA,
    ability_data: data::ABILITY_ROWS,
};
