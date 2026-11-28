//! What Earthshaker is made of: his body, his five abilities, his talent tree and the hero row.

use bota_proto::{AbilityId, Aim, Attributes, EffectId, HeroId};

use super::data::{
    EARTHSHAKER_AFTERSHOCK, EARTHSHAKER_ECHO_SLAM, EARTHSHAKER_ENCHANT_TOTEM, EARTHSHAKER_FISSURE,
    EARTHSHAKER_SLUGGER, NPC_DOTA_HERO_EARTHSHAKER as DATA,
};
use super::numbers::{
    EARTHSHAKER_TURN_RATE_BRADS, ECHO_SLAM_CAST_POINT_MS, ECHO_SLAM_COOLDOWN,
    ECHO_SLAM_DAMAGE_RANGE, ECHO_SLAM_MANA, ENCHANT_TOTEM_CAST_POINT_MS, ENCHANT_TOTEM_COOLDOWN,
    ENCHANT_TOTEM_MANA, FISSURE_CAST_POINT_MS, FISSURE_COOLDOWN, FISSURE_MANA, FISSURE_RANGE,
};
use crate::CastRange;
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, Buff, Growth, HERO, HeroDef, ModifierKind, Pierces, Talent,
    TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
    stated_breakable,
};

/// Earthshaker: melee strength hero at Dota 7.42's numbers.
/// Attack animation backswing is 0.863s (Liquipedia *Earthshaker*: 0.467 + 0.863).
pub const EARTHSHAKER: UnitDef = UnitDef {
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
    attack_backswing: 863,
    projectile_speed: None,
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: EARTHSHAKER_TURN_RATE_BRADS,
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
    innate: &[ModifierKind::StatBuff {
        effect: EffectId::SLUGGER,
        buff: Buff::EMPTY,
        undispellable: true,
    }],
    ..HERO
};

const _: () = assert!(DATA.melee, "Earthshaker swings by hand: no projectile");

/// Earthshaker's talents, in his script's order (left of each tier first).
pub const EARTHSHAKER_TALENTS: TalentTree = [
    Talent::FissureDamage,
    Talent::AttackBaseDamage25,
    Talent::AftershockDamage,
    Talent::FissureRange,
    Talent::EnchantTotemDamage,
    Talent::EchoSlamDamage,
    Talent::EnchantTotemCooldown,
    Talent::EchoSlamCooldown,
];

const _: () = {
    let mut at = 0;
    while at < EARTHSHAKER_TALENTS.len() {
        assert!(
            str_eq(EARTHSHAKER_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Earthshaker's hero row: his body, four slotted abilities, Slugger innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::EARTHSHAKER,
    key: "npc_dota_hero_earthshaker",

    unit: &EARTHSHAKER,
    abilities: &[
        AbilityId::FISSURE,
        AbilityId::ENCHANT_TOTEM,
        AbilityId::AFTERSHOCK,
        AbilityId::ECHO_SLAM,
    ],
    innate: Some(AbilityId::SLUGGER),
    talents: Some(&EARTHSHAKER_TALENTS),
};

pub const FISSURE: AbilityDef = AbilityDef {
    id: AbilityId::FISSURE,
    key: EARTHSHAKER_FISSURE.key,

    aim: Aim::Point,
    max_level: EARTHSHAKER_FISSURE.max_level,
    passive: false,
    mana: &FISSURE_MANA,
    cooldown: &FISSURE_COOLDOWN,
    range: FISSURE_RANGE,
    point: FISSURE_CAST_POINT_MS,
    pierces: Pierces::No,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&EARTHSHAKER_FISSURE)
}
.with_cast_range(CastRange::Value(
    &super::data::EARTHSHAKER_FISSURE_V.ability_cast_range,
));

pub const ENCHANT_TOTEM: AbilityDef = AbilityDef {
    id: AbilityId::ENCHANT_TOTEM,
    key: EARTHSHAKER_ENCHANT_TOTEM.key,

    max_level: EARTHSHAKER_ENCHANT_TOTEM.max_level,
    passive: false,
    mana: &ENCHANT_TOTEM_MANA,
    cooldown: &ENCHANT_TOTEM_COOLDOWN,
    point: ENCHANT_TOTEM_CAST_POINT_MS,
    pierces: Pierces::No,
    ..imported_facts(&EARTHSHAKER_ENCHANT_TOTEM)
};

pub const AFTERSHOCK: AbilityDef = AbilityDef {
    id: AbilityId::AFTERSHOCK,
    key: EARTHSHAKER_AFTERSHOCK.key,

    max_level: EARTHSHAKER_AFTERSHOCK.max_level,
    pierces: Pierces::No,
    ..imported_facts(&EARTHSHAKER_AFTERSHOCK)
};

pub const ECHO_SLAM: AbilityDef = AbilityDef {
    id: AbilityId::ECHO_SLAM,
    key: EARTHSHAKER_ECHO_SLAM.key,

    max_level: EARTHSHAKER_ECHO_SLAM.max_level,
    passive: false,
    ultimate: EARTHSHAKER_ECHO_SLAM.ultimate,
    mana: &ECHO_SLAM_MANA,
    cooldown: &ECHO_SLAM_COOLDOWN,
    range: ECHO_SLAM_DAMAGE_RANGE,
    point: ECHO_SLAM_CAST_POINT_MS,
    pierces: Pierces::No,
    ..imported_facts(&EARTHSHAKER_ECHO_SLAM)
};

pub const SLUGGER: AbilityDef = AbilityDef {
    id: AbilityId::SLUGGER,
    key: EARTHSHAKER_SLUGGER.key,

    max_level: EARTHSHAKER_SLUGGER.max_level,
    pierces: Pierces::No,
    ..imported_facts(&EARTHSHAKER_SLUGGER)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (&EARTHSHAKER_FISSURE, Behavior::POINT),
        (&EARTHSHAKER_ENCHANT_TOTEM, Behavior::NO_TARGET),
        (&EARTHSHAKER_AFTERSHOCK, Behavior::PASSIVE),
        (&EARTHSHAKER_ECHO_SLAM, Behavior::NO_TARGET),
        (&EARTHSHAKER_SLUGGER, Behavior::PASSIVE),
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
    assert!(matches!(EARTHSHAKER_FISSURE.pierces_immunity, Some(false)));
    assert!(matches!(
        EARTHSHAKER_FISSURE.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        EARTHSHAKER_FISSURE
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(matches!(
        EARTHSHAKER_AFTERSHOCK.pierces_immunity,
        Some(false)
    ));
    assert!(stated_breakable(&EARTHSHAKER_AFTERSHOCK));
    assert!(matches!(
        EARTHSHAKER_ECHO_SLAM.pierces_immunity,
        Some(false)
    ));
    assert!(EARTHSHAKER_SLUGGER.innate);
    assert!(stated_breakable(&EARTHSHAKER_SLUGGER));
};
