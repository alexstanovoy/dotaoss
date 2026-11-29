//! What Sniper is made of: his body, his six abilities, his talent tree and the hero row.

use bota_proto::{AbilityId, Aim, Attributes, HeroId};

use super::data::{
    NPC_DOTA_HERO_SNIPER as DATA, SNIPER_ASSASSINATE, SNIPER_CONCUSSIVE_GRENADE, SNIPER_HEADSHOT,
    SNIPER_KEEN_SCOPE, SNIPER_SHRAPNEL, SNIPER_TAKE_AIM,
};
use super::numbers::{
    ASSASSINATE_CAST_POINT_MS, ASSASSINATE_COOLDOWN, ASSASSINATE_MANA, ASSASSINATE_RANGE,
    CONCUSSIVE_GRENADE_CAST_POINT_MS, CONCUSSIVE_GRENADE_COOLDOWN, CONCUSSIVE_GRENADE_MANA,
    CONCUSSIVE_GRENADE_RANGE, SHRAPNEL_CAST_POINT_MS, SHRAPNEL_MANA, SHRAPNEL_RANGE,
    SNIPER_TURN_RATE_BRADS, TAKE_AIM_COOLDOWN, TAKE_AIM_MANA,
};
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, Pierces, Talent,
    TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
    stated_breakable,
};

/// Sniper: ranged agility hero at Dota 7.42's numbers.
/// Attack animation backswing is 0.7s (Liquipedia *Sniper*: 0.17 + 0.7).
pub const SNIPER: UnitDef = UnitDef {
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
    attack_backswing: 700,
    projectile_speed: Some(DATA.projectile_speed),
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: SNIPER_TURN_RATE_BRADS,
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

const _: () = assert!(!DATA.melee, "Sniper is ranged");

/// Sniper's talents, in his script's order (left of each tier first).
pub const SNIPER_TALENTS: TalentTree = [
    Talent::HeadshotDamage,
    Talent::TakeAimRange,
    Talent::AssassinateDamage,
    Talent::TakeAimAttackSpeed,
    Talent::ShrapnelDamage,
    Talent::TakeAimDuration,
    Talent::HeadshotKnockback,
    Talent::ShrapnelChargeRestore,
];

const _: () = {
    let mut at = 0;
    while at < SNIPER_TALENTS.len() {
        assert!(
            str_eq(SNIPER_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Sniper's hero row: his body, five slotted abilities (including Shard-granted
/// Concussive Grenade), Keen Scope innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SNIPER,
    key: "npc_dota_hero_sniper",

    unit: &SNIPER,
    abilities: &[
        AbilityId::SHRAPNEL,
        AbilityId::HEADSHOT,
        AbilityId::TAKE_AIM,
        AbilityId::CONCUSSIVE_GRENADE,
        AbilityId::ASSASSINATE,
    ],
    innate: Some(AbilityId::KEEN_SCOPE),
    talents: Some(&SNIPER_TALENTS),
};

pub const SHRAPNEL: AbilityDef = AbilityDef {
    id: AbilityId::SHRAPNEL,
    key: SNIPER_SHRAPNEL.key,

    aim: Aim::Point,
    max_level: SNIPER_SHRAPNEL.max_level,
    passive: false,
    mana: &SHRAPNEL_MANA,
    cooldown: &[0],
    range: SHRAPNEL_RANGE,
    point: SHRAPNEL_CAST_POINT_MS,
    pierces: Pierces::No,
    ..imported_facts(&SNIPER_SHRAPNEL)
};

pub const HEADSHOT: AbilityDef = AbilityDef {
    id: AbilityId::HEADSHOT,
    key: SNIPER_HEADSHOT.key,

    max_level: SNIPER_HEADSHOT.max_level,
    pierces: Pierces::No,
    ..imported_facts(&SNIPER_HEADSHOT)
};

pub const TAKE_AIM: AbilityDef = AbilityDef {
    id: AbilityId::TAKE_AIM,
    key: SNIPER_TAKE_AIM.key,

    max_level: SNIPER_TAKE_AIM.max_level,
    passive: false,
    immediate: true,
    mana: &TAKE_AIM_MANA,
    cooldown: &TAKE_AIM_COOLDOWN,
    pierces: Pierces::No,
    ..imported_facts(&SNIPER_TAKE_AIM)
};

pub const CONCUSSIVE_GRENADE: AbilityDef = AbilityDef {
    id: AbilityId::CONCUSSIVE_GRENADE,
    key: SNIPER_CONCUSSIVE_GRENADE.key,

    aim: Aim::Point,
    max_level: SNIPER_CONCUSSIVE_GRENADE.max_level,
    passive: false,
    mana: &CONCUSSIVE_GRENADE_MANA,
    cooldown: &CONCUSSIVE_GRENADE_COOLDOWN,
    range: CONCUSSIVE_GRENADE_RANGE,
    point: CONCUSSIVE_GRENADE_CAST_POINT_MS,
    pierces: Pierces::No,
    granted_by_shard: true,
    ..imported_facts(&SNIPER_CONCUSSIVE_GRENADE)
};

pub const KEEN_SCOPE: AbilityDef = AbilityDef {
    id: AbilityId::KEEN_SCOPE,
    key: SNIPER_KEEN_SCOPE.key,

    max_level: SNIPER_KEEN_SCOPE.max_level,
    ..imported_facts(&SNIPER_KEEN_SCOPE)
};

pub const ASSASSINATE: AbilityDef = AbilityDef {
    id: AbilityId::ASSASSINATE,
    key: SNIPER_ASSASSINATE.key,

    aim: Aim::Unit,
    max_level: SNIPER_ASSASSINATE.max_level,
    passive: false,
    ultimate: SNIPER_ASSASSINATE.ultimate,
    at_an_enemy: true,
    mana: &ASSASSINATE_MANA,
    cooldown: &ASSASSINATE_COOLDOWN,
    range: ASSASSINATE_RANGE,
    point: ASSASSINATE_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Impact,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&SNIPER_ASSASSINATE)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (&SNIPER_SHRAPNEL, Behavior::POINT.and(Behavior::AOE)),
        (&SNIPER_HEADSHOT, Behavior::PASSIVE),
        (&SNIPER_TAKE_AIM, Behavior::NO_TARGET),
        (
            &SNIPER_CONCUSSIVE_GRENADE,
            Behavior::POINT.and(Behavior::AOE),
        ),
        (&SNIPER_KEEN_SCOPE, Behavior::PASSIVE),
        (&SNIPER_ASSASSINATE, Behavior::UNIT_TARGET),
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
    assert!(matches!(SNIPER_SHRAPNEL.pierces_immunity, Some(false)));
    assert!(matches!(SNIPER_HEADSHOT.pierces_immunity, Some(false)));
    assert!(stated_breakable(&SNIPER_HEADSHOT));
    assert!(stated_breakable(&SNIPER_KEEN_SCOPE));
    assert!(SNIPER_KEEN_SCOPE.innate);
    assert!(matches!(
        SNIPER_CONCUSSIVE_GRENADE.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(SNIPER_ASSASSINATE.pierces_immunity, Some(false)));
    assert!(matches!(
        SNIPER_ASSASSINATE.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        SNIPER_ASSASSINATE
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
};
