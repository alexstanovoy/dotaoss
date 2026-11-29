//! What Necrophos is made of: his body, his abilities, his talent tree and the hero row.

use bota_proto::{AbilityId, Aim, Attributes, HeroId, UnitKind};

use super::data::{
    NECROLYTE_DEATH_PULSE, NECROLYTE_DEATH_SEEKER, NECROLYTE_GHOST_SHROUD,
    NECROLYTE_HEARTSTOPPER_AURA, NECROLYTE_REAPERS_SCYTHE, NECROLYTE_SADIST,
    NPC_DOTA_HERO_NECROLYTE as DATA,
};
use super::numbers::{
    DEATH_PULSE_CAST_POINT_MS, DEATH_PULSE_COOLDOWN, DEATH_PULSE_MANA, DEATH_PULSE_RADIUS,
    DEATH_SEEKER_CAST_POINT_MS, DEATH_SEEKER_COOLDOWN, DEATH_SEEKER_MANA, DEATH_SEEKER_RANGE,
    GHOST_SHROUD_COOLDOWN, GHOST_SHROUD_MANA, NECROPHOS_TURN_RATE_BRADS,
    REAPERS_SCYTHE_CAST_POINT_MS, REAPERS_SCYTHE_COOLDOWN, REAPERS_SCYTHE_MANA,
    REAPERS_SCYTHE_RANGE,
};
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, Pierces, Talent,
    TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
};

/// Necrophos: ranged intelligence hero at Dota 7.42's numbers.
/// Attack animation backswing is 0.47s (0.3 + 0.47).
pub const NECROPHOS: UnitDef = UnitDef {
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
    attack_backswing: 470,
    projectile_speed: Some(DATA.projectile_speed),
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: NECROPHOS_TURN_RATE_BRADS,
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
    ..HERO
};

const _: () = assert!(!DATA.melee, "Necrophos is ranged");

/// Necrophos's talents, in his script's order (left of each tier first).
pub const NECROPHOS_TALENTS: TalentTree = [
    Talent::SadistDuration,
    Talent::GhostShroudCooldown,
    Talent::DeathPulseHeal,
    Talent::GhostShroudSlow,
    Talent::HeartstopperHealReduction,
    Talent::SpellAoe50,
    Talent::DeathPulseCooldown,
    Talent::ReapersScytheDamage,
];

const _: () = {
    let mut at = 0;
    while at < NECROPHOS_TALENTS.len() {
        assert!(
            str_eq(NECROPHOS_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Necrophos's hero row: his body, five slotted abilities (including Shard-granted Death Seeker),
/// Sadist innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::NECROPHOS,
    key: "npc_dota_hero_necrolyte",

    unit: &NECROPHOS,
    abilities: &[
        AbilityId::DEATH_PULSE,
        AbilityId::GHOST_SHROUD,
        AbilityId::HEARTSTOPPER_AURA,
        AbilityId::DEATH_SEEKER,
        AbilityId::REAPERS_SCYTHE,
    ],
    innate: Some(AbilityId::SADIST),
    talents: Some(&NECROPHOS_TALENTS),
};

pub const DEATH_PULSE: AbilityDef = AbilityDef {
    id: AbilityId::DEATH_PULSE,
    key: NECROLYTE_DEATH_PULSE.key,

    max_level: NECROLYTE_DEATH_PULSE.max_level,
    passive: false,
    mana: &DEATH_PULSE_MANA,
    cooldown: &DEATH_PULSE_COOLDOWN,
    range: DEATH_PULSE_RADIUS,
    point: DEATH_PULSE_CAST_POINT_MS,
    pierces: Pierces::No,
    ..imported_facts(&NECROLYTE_DEATH_PULSE)
};

pub const GHOST_SHROUD: AbilityDef = AbilityDef {
    id: AbilityId::GHOST_SHROUD,
    key: NECROLYTE_GHOST_SHROUD.key,

    max_level: NECROLYTE_GHOST_SHROUD.max_level,
    passive: false,
    immediate: true,
    mana: &GHOST_SHROUD_MANA,
    cooldown: &GHOST_SHROUD_COOLDOWN,
    pierces: Pierces::No,
    ..imported_facts(&NECROLYTE_GHOST_SHROUD)
};

pub const HEARTSTOPPER_AURA: AbilityDef = AbilityDef {
    id: AbilityId::HEARTSTOPPER_AURA,
    key: NECROLYTE_HEARTSTOPPER_AURA.key,

    max_level: NECROLYTE_HEARTSTOPPER_AURA.max_level,
    pierces: Pierces::Yes,
    ..imported_facts(&NECROLYTE_HEARTSTOPPER_AURA)
};

pub const DEATH_SEEKER: AbilityDef = AbilityDef {
    id: AbilityId::DEATH_SEEKER,
    key: NECROLYTE_DEATH_SEEKER.key,

    aim: Aim::Unit,
    max_level: NECROLYTE_DEATH_SEEKER.max_level,
    passive: false,
    mana: &DEATH_SEEKER_MANA,
    cooldown: &DEATH_SEEKER_COOLDOWN,
    range: DEATH_SEEKER_RANGE,
    point: DEATH_SEEKER_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Impact,
    root_disables: true,
    granted_by_shard: true,
    targets: TargetFilter::HEROES_AND_BASIC,
    ..imported_facts(&NECROLYTE_DEATH_SEEKER)
};

pub const SADIST: AbilityDef = AbilityDef {
    id: AbilityId::SADIST,
    key: NECROLYTE_SADIST.key,

    max_level: NECROLYTE_SADIST.max_level,
    ..imported_facts(&NECROLYTE_SADIST)
};

pub const REAPERS_SCYTHE: AbilityDef = AbilityDef {
    id: AbilityId::REAPERS_SCYTHE,
    key: NECROLYTE_REAPERS_SCYTHE.key,

    aim: Aim::Unit,
    max_level: NECROLYTE_REAPERS_SCYTHE.max_level,
    passive: false,
    ultimate: NECROLYTE_REAPERS_SCYTHE.ultimate,
    at_an_enemy: true,
    mana: &REAPERS_SCYTHE_MANA,
    cooldown: &REAPERS_SCYTHE_COOLDOWN,
    range: REAPERS_SCYTHE_RANGE,
    point: REAPERS_SCYTHE_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Cast,
    targets: TargetFilter::of(&[UnitKind::Hero], false),
    ..imported_facts(&NECROLYTE_REAPERS_SCYTHE)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (&NECROLYTE_DEATH_PULSE, Behavior::NO_TARGET),
        (
            &NECROLYTE_GHOST_SHROUD,
            Behavior::NO_TARGET.and(Behavior::IMMEDIATE),
        ),
        (
            &NECROLYTE_HEARTSTOPPER_AURA,
            Behavior::PASSIVE.and(Behavior::AURA),
        ),
        (
            &NECROLYTE_DEATH_SEEKER,
            Behavior::UNIT_TARGET.and(Behavior::ROOT_DISABLES),
        ),
        (&NECROLYTE_SADIST, Behavior::PASSIVE),
        (&NECROLYTE_REAPERS_SCYTHE, Behavior::UNIT_TARGET),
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
    assert!(matches!(
        NECROLYTE_DEATH_PULSE.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        NECROLYTE_HEARTSTOPPER_AURA.pierces_immunity,
        Some(true)
    ));
    assert!(matches!(
        NECROLYTE_REAPERS_SCYTHE.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        NECROLYTE_REAPERS_SCYTHE.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(NECROLYTE_REAPERS_SCYTHE.target_types.is(UnitTargets::HERO));
    assert!(matches!(
        NECROLYTE_DEATH_SEEKER.target_team,
        Some(TargetTeam::Both)
    ));
    assert!(
        NECROLYTE_DEATH_SEEKER
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(NECROLYTE_SADIST.innate);
};
