//! What Tidehunter is made of: his body, his six abilities, his talent tree and the hero row.

use bota_proto::{AbilityId, Aim, Attributes, HeroId, UnitKind};

use super::data::{
    NPC_DOTA_HERO_TIDEHUNTER as DATA, TIDEHUNTER_ANCHOR_SMASH, TIDEHUNTER_DEAD_IN_THE_WATER,
    TIDEHUNTER_GUSH, TIDEHUNTER_KRAKEN_SHELL, TIDEHUNTER_LEVIATHANS_CATCH, TIDEHUNTER_RAVAGE,
};
use super::numbers::{
    ANCHOR_SMASH_CAST_POINT_MS, ANCHOR_SMASH_COOLDOWN, ANCHOR_SMASH_MANA,
    DEAD_IN_THE_WATER_ATTACKS, DEAD_IN_THE_WATER_CAST_POINT_MS, DEAD_IN_THE_WATER_COOLDOWN,
    DEAD_IN_THE_WATER_MANA, DEAD_IN_THE_WATER_RANGE, GUSH_CAST_POINT_MS, GUSH_COOLDOWN, GUSH_MANA,
    GUSH_RANGE, KRAKEN_SHELL_CAST_POINT_MS, KRAKEN_SHELL_COOLDOWN, KRAKEN_SHELL_MANA,
    RAVAGE_CAST_POINT_MS, RAVAGE_COOLDOWN, RAVAGE_MANA, RAVAGE_RADIUS, TIDEHUNTER_TURN_RATE_BRADS,
};
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, HitCount, ModifierKind,
    OBSERVER_WARD, Pierces, Talent, TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets,
    fixed, per_tick_of, stated_breakable,
};

/// Tidehunter: melee strength hero at Dota 7.42's numbers.
/// Attack animation backswing is 0.56s (Liquipedia *Tidehunter*: 0.6 + 0.56).
pub const TIDEHUNTER: UnitDef = UnitDef {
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
    attack_backswing: 560,
    projectile_speed: None,
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: TIDEHUNTER_TURN_RATE_BRADS,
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
    innate: &[
        ModifierKind::KrakenShell {
            accumulated: 0,
            reset_at: 0,
        },
        ModifierKind::leviathans_catch(0),
    ],
    ..HERO
};

/// Destructible anchor unit spawned by Dead in the Water (`4` hero attacks to destroy).
pub const DEAD_IN_THE_WATER_ANCHOR: UnitDef = UnitDef {
    neutral_ward_target: false,
    kind: UnitKind::Ward,
    max_hp: DEAD_IN_THE_WATER_ATTACKS as i32,
    hit_count: Some(HitCount::hits(
        DEAD_IN_THE_WATER_ATTACKS,
        DEAD_IN_THE_WATER_ATTACKS,
        DEAD_IN_THE_WATER_ATTACKS * 2,
    )),
    day_vision: 0,
    night_vision: 0,
    move_speed: 0,
    hides: false,
    ..OBSERVER_WARD
};

/// Destructible fish unit spawned by Leviathan's Catch (`1` attack to destroy).
pub const LEVIATHANS_CATCH_FISH: UnitDef = UnitDef {
    neutral_ward_target: false,
    kind: UnitKind::Ward,
    max_hp: 1,
    hit_count: Some(HitCount::hits(1, 1, 1)),
    day_vision: 0,
    night_vision: 0,
    move_speed: 0,
    hides: false,
    ..OBSERVER_WARD
};

const _: () = assert!(DATA.melee, "Tidehunter swings by hand: no projectile");

/// Tidehunter's talents, in his script's order (left of each tier first).
pub const TIDEHUNTER_TALENTS: TalentTree = [
    Talent::GushSlow,
    Talent::AnchorSmashReduction,
    Talent::RavageCooldown,
    Talent::GushDamage,
    Talent::GushArmor,
    Talent::KrakenShellSmash,
    Talent::AnchorSmashBuildings,
    Talent::RavageStun,
];

const _: () = {
    let mut at = 0;
    while at < TIDEHUNTER_TALENTS.len() {
        assert!(
            str_eq(TIDEHUNTER_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Tidehunter's hero row: his body, five slotted abilities (including Shard), innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::TIDEHUNTER,
    key: "npc_dota_hero_tidehunter",

    unit: &TIDEHUNTER,
    abilities: &[
        AbilityId::GUSH,
        AbilityId::KRAKEN_SHELL,
        AbilityId::ANCHOR_SMASH,
        AbilityId::DEAD_IN_THE_WATER,
        AbilityId::RAVAGE,
    ],
    innate: Some(AbilityId::LEVIATHANS_CATCH),
    talents: Some(&TIDEHUNTER_TALENTS),
};

pub const GUSH: AbilityDef = AbilityDef {
    id: AbilityId::GUSH,
    key: TIDEHUNTER_GUSH.key,

    aim: Aim::Unit,
    max_level: TIDEHUNTER_GUSH.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &GUSH_MANA,
    cooldown: &GUSH_COOLDOWN,
    range: GUSH_RANGE,
    point: GUSH_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Impact,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&TIDEHUNTER_GUSH)
};

pub const KRAKEN_SHELL: AbilityDef = AbilityDef {
    id: AbilityId::KRAKEN_SHELL,
    key: TIDEHUNTER_KRAKEN_SHELL.key,

    max_level: TIDEHUNTER_KRAKEN_SHELL.max_level,
    passive: false,
    mana: &KRAKEN_SHELL_MANA,
    cooldown: &KRAKEN_SHELL_COOLDOWN,
    point: KRAKEN_SHELL_CAST_POINT_MS,
    ..imported_facts(&TIDEHUNTER_KRAKEN_SHELL)
};

pub const ANCHOR_SMASH: AbilityDef = AbilityDef {
    id: AbilityId::ANCHOR_SMASH,
    key: TIDEHUNTER_ANCHOR_SMASH.key,

    max_level: TIDEHUNTER_ANCHOR_SMASH.max_level,
    passive: false,
    mana: &ANCHOR_SMASH_MANA,
    cooldown: &ANCHOR_SMASH_COOLDOWN,
    point: ANCHOR_SMASH_CAST_POINT_MS,
    pierces: Pierces::No,
    ..imported_facts(&TIDEHUNTER_ANCHOR_SMASH)
};

pub const DEAD_IN_THE_WATER: AbilityDef = AbilityDef {
    id: AbilityId::DEAD_IN_THE_WATER,
    key: TIDEHUNTER_DEAD_IN_THE_WATER.key,

    aim: Aim::Unit,
    max_level: TIDEHUNTER_DEAD_IN_THE_WATER.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &DEAD_IN_THE_WATER_MANA,
    cooldown: &DEAD_IN_THE_WATER_COOLDOWN,
    range: DEAD_IN_THE_WATER_RANGE,
    point: DEAD_IN_THE_WATER_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Impact,
    targets: TargetFilter::of(&[UnitKind::Hero], false),
    granted_by_shard: true,
    ..imported_facts(&TIDEHUNTER_DEAD_IN_THE_WATER)
};

pub const RAVAGE: AbilityDef = AbilityDef {
    id: AbilityId::RAVAGE,
    key: TIDEHUNTER_RAVAGE.key,

    max_level: TIDEHUNTER_RAVAGE.max_level,
    passive: false,
    ultimate: TIDEHUNTER_RAVAGE.ultimate,
    mana: &RAVAGE_MANA,
    cooldown: &RAVAGE_COOLDOWN,
    range: RAVAGE_RADIUS,
    point: RAVAGE_CAST_POINT_MS,
    pierces: Pierces::No,
    ..imported_facts(&TIDEHUNTER_RAVAGE)
};

/// Tidehunter's innate: Leviathan's Catch, active from level 1.
pub const LEVIATHANS_CATCH: AbilityDef = AbilityDef {
    id: AbilityId::LEVIATHANS_CATCH,
    key: TIDEHUNTER_LEVIATHANS_CATCH.key,

    max_level: TIDEHUNTER_LEVIATHANS_CATCH.max_level,
    ..imported_facts(&TIDEHUNTER_LEVIATHANS_CATCH)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (&TIDEHUNTER_GUSH, Behavior::UNIT_TARGET),
        (&TIDEHUNTER_KRAKEN_SHELL, Behavior::NO_TARGET),
        (&TIDEHUNTER_ANCHOR_SMASH, Behavior::NO_TARGET),
        (&TIDEHUNTER_DEAD_IN_THE_WATER, Behavior::UNIT_TARGET),
        (&TIDEHUNTER_RAVAGE, Behavior::NO_TARGET),
        (&TIDEHUNTER_LEVIATHANS_CATCH, Behavior::PASSIVE),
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
    assert!(matches!(TIDEHUNTER_GUSH.pierces_immunity, Some(false)));
    assert!(matches!(
        TIDEHUNTER_GUSH.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        TIDEHUNTER_GUSH
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(stated_breakable(&TIDEHUNTER_KRAKEN_SHELL));
    assert!(matches!(
        TIDEHUNTER_ANCHOR_SMASH.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        TIDEHUNTER_DEAD_IN_THE_WATER.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        TIDEHUNTER_DEAD_IN_THE_WATER.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        TIDEHUNTER_DEAD_IN_THE_WATER
            .target_types
            .is(UnitTargets::HERO)
    );
    assert!(matches!(TIDEHUNTER_RAVAGE.pierces_immunity, Some(false)));
    assert!(TIDEHUNTER_LEVIATHANS_CATCH.innate);
};
