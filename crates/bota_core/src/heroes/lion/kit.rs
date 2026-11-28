//! What Lion is made of: his body, his five abilities, his talent tree and the hero row.

use bota_proto::{AbilityId, Aim, Attributes, HeroId};

use super::data::{
    LION_FINGER_OF_DEATH, LION_IMPALE, LION_MANA_DRAIN, LION_TO_HELL_AND_BACK, LION_VOODOO,
    NPC_DOTA_HERO_LION as DATA,
};
use super::numbers::{
    EARTH_SPIKE_CAST_POINT_MS, EARTH_SPIKE_COOLDOWN, EARTH_SPIKE_MANA, EARTH_SPIKE_RANGE,
    FINGER_CAST_POINT_MS, FINGER_COOLDOWN, FINGER_MANA, FINGER_RANGE, HEX_CAST_POINT_MS,
    HEX_COOLDOWN, HEX_MANA, HEX_RANGE, LION_TURN_RATE_BRADS, MANA_DRAIN_CAST_POINT_MS,
    MANA_DRAIN_CHANNEL_TICKS, MANA_DRAIN_COOLDOWN, MANA_DRAIN_MANA, MANA_DRAIN_RANGE,
};
use crate::CastRange;
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, Pierces, Talent,
    TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
};

/// Lion: ranged intelligence hero at Dota 7.42's numbers (`BaseAttackSpeed` 115).
/// Attack animation backswing is 0.74s (Liquipedia *Lion*: 0.43 + 0.74).
pub const LION: UnitDef = UnitDef {
    attributes: Attributes {
        strength: fixed(DATA.strength),
        agility: fixed(DATA.agility),
        intelligence: fixed(DATA.intelligence),
    },
    primary: DATA.primary,
    max_hp: DATA.health,
    max_mana: DATA.mana,
    hp_regen: per_tick_of(DATA.health_regen),
    mana_regen: per_tick_of(DATA.mana_regen),
    damage: DATA.damage_min,
    damage_spread: DATA.damage_max - DATA.damage_min,
    attack_range: DATA.attack_range,
    acquisition: DATA.acquisition,
    attack_time: DATA.attack_rate.0,
    attack_speed: DATA.base_attack_speed,
    attack_point: DATA.attack_point.0,
    attack_backswing: 740,
    projectile_speed: Some(DATA.projectile_speed),
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: LION_TURN_RATE_BRADS,
    day_vision: DATA.day_vision,
    night_vision: DATA.night_vision,
    per_level: Growth {
        attributes: Attributes {
            strength: fixed(DATA.strength_gain),
            agility: fixed(DATA.agility_gain),
            intelligence: fixed(DATA.intelligence_gain),
        },
        ..NO_GROWTH
    },
    innate: &[],
    ..HERO
};

const _: () = assert!(!DATA.melee, "Lion attacks at range by default");
const _: () = assert!(DATA.base_attack_speed == 115, "Lion 7.42 BaseAttackSpeed");

/// Lion's talents, in his script's order (left of each tier first).
pub const LION_TALENTS: TalentTree = [
    Talent::MoveSpeed20,
    Talent::ManaDrainSlow,
    Talent::ManaDrainRate,
    Talent::HexCooldown,
    Talent::EarthSpikeCone,
    Talent::FingerDamagePerKill,
    Talent::EarthSpikeRange,
    Talent::HexAoe,
];

const _: () = {
    let mut at = 0;
    while at < LION_TALENTS.len() {
        assert!(
            str_eq(LION_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Lion's hero row: his body, four slotted abilities, To Hell and Back innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LION,
    key: "npc_dota_hero_lion",

    unit: &LION,
    abilities: &[
        AbilityId::EARTH_SPIKE,
        AbilityId::HEX,
        AbilityId::MANA_DRAIN,
        AbilityId::FINGER_OF_DEATH,
    ],
    innate: Some(AbilityId::TO_HELL_AND_BACK),
    talents: Some(&LION_TALENTS),
};

pub const EARTH_SPIKE: AbilityDef = AbilityDef {
    id: AbilityId::EARTH_SPIKE,
    key: LION_IMPALE.key,

    aim: Aim::Point,
    point_or_unit: true,
    max_level: LION_IMPALE.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &EARTH_SPIKE_MANA,
    cooldown: &EARTH_SPIKE_COOLDOWN,
    range: EARTH_SPIKE_RANGE,
    point: EARTH_SPIKE_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Never,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&LION_IMPALE)
}
.with_cast_range(CastRange::Value(
    &super::data::LION_IMPALE_V.ability_cast_range,
));

pub const HEX: AbilityDef = AbilityDef {
    id: AbilityId::HEX,
    key: LION_VOODOO.key,

    aim: Aim::Unit,
    max_level: LION_VOODOO.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &HEX_MANA,
    cooldown: &HEX_COOLDOWN,
    range: HEX_RANGE[0],
    point: HEX_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Cast,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&LION_VOODOO)
}
.with_cast_range(CastRange::EddaLevels(super::data::LION_VOODOO.cast_range));

pub const MANA_DRAIN: AbilityDef = AbilityDef {
    id: AbilityId::MANA_DRAIN,
    key: LION_MANA_DRAIN.key,

    aim: Aim::Unit,
    max_level: LION_MANA_DRAIN.max_level,
    passive: false,
    at_an_enemy: false,
    mana: &MANA_DRAIN_MANA,
    cooldown: &MANA_DRAIN_COOLDOWN,
    range: MANA_DRAIN_RANGE,
    point: MANA_DRAIN_CAST_POINT_MS,
    duration: MANA_DRAIN_CHANNEL_TICKS,
    pierces: Pierces::No,
    block: BlockTiming::Cast,
    targets: TargetFilter::HEROES_AND_BASIC,
    ..imported_facts(&LION_MANA_DRAIN)
};

pub const FINGER_OF_DEATH: AbilityDef = AbilityDef {
    id: AbilityId::FINGER_OF_DEATH,
    key: LION_FINGER_OF_DEATH.key,

    aim: Aim::Unit,
    max_level: LION_FINGER_OF_DEATH.max_level,
    passive: false,
    ultimate: LION_FINGER_OF_DEATH.ultimate,
    at_an_enemy: true,
    mana: &FINGER_MANA,
    cooldown: &FINGER_COOLDOWN,
    range: FINGER_RANGE,
    point: FINGER_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Cast,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    alt_cast: true,
    ..imported_facts(&LION_FINGER_OF_DEATH)
};

/// Lion's innate: To Hell and Back, active from level 1.
pub const TO_HELL_AND_BACK: AbilityDef = AbilityDef {
    id: AbilityId::TO_HELL_AND_BACK,
    key: LION_TO_HELL_AND_BACK.key,

    max_level: LION_TO_HELL_AND_BACK.max_level,
    ..imported_facts(&LION_TO_HELL_AND_BACK)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (&LION_IMPALE, Behavior::POINT.and(Behavior::UNIT_TARGET)),
        (&LION_VOODOO, Behavior::UNIT_TARGET),
        (
            &LION_MANA_DRAIN,
            Behavior::UNIT_TARGET.and(Behavior::CHANNELLED),
        ),
        (&LION_TO_HELL_AND_BACK, Behavior::PASSIVE),
        (
            &LION_FINGER_OF_DEATH,
            Behavior::UNIT_TARGET.and(Behavior::ALT_CASTABLE),
        ),
    ];
    let mut at = 0;
    while at < aimed.len() {
        let (data, aim): (&AbilityData, Behavior) = aimed[at];
        assert!(data.behavior.has(aim));
        assert!(
            str_eq(DATA.abilities[at], data.key),
            "slot order as the script's"
        );
        at += 1;
    }
    assert!(DATA.abilities.len() == aimed.len());
    assert!(matches!(LION_IMPALE.pierces_immunity, Some(false)));
    assert!(matches!(LION_IMPALE.target_team, Some(TargetTeam::Enemy)));
    assert!(
        LION_IMPALE
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(matches!(LION_VOODOO.pierces_immunity, Some(false)));
    assert!(matches!(LION_MANA_DRAIN.pierces_immunity, Some(false)));
    assert!(matches!(LION_FINGER_OF_DEATH.pierces_immunity, Some(false)));
    assert!(LION_TO_HELL_AND_BACK.innate);
};
