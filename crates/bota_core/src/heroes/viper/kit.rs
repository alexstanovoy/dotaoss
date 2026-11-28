//! What Viper is made of: his body, his abilities, his talent tree and the hero row.

use bota_proto::{AbilityId, Aim, Attributes, HeroId};

use super::data::{
    NPC_DOTA_HERO_VIPER as DATA, VIPER_CORROSIVE_SKIN, VIPER_NETHERTOXIN, VIPER_NOSE_DIVE,
    VIPER_POISON_ATTACK, VIPER_PREDATOR, VIPER_VIPER_STRIKE,
};
use super::numbers::{
    NETHERTOXIN_CAST_POINT_MS, NETHERTOXIN_COOLDOWN, NETHERTOXIN_MANA, NETHERTOXIN_RANGE,
    NOSE_DIVE_CAST_POINT_MS, NOSE_DIVE_COOLDOWN, NOSE_DIVE_MANA, NOSE_DIVE_RANGE,
    POISON_ATTACK_MANA, POISON_ATTACK_RANGE, VIPER_STRIKE_CAST_POINT_MS, VIPER_STRIKE_COOLDOWN,
    VIPER_STRIKE_MANA, VIPER_STRIKE_RANGE, VIPER_TURN_RATE_BRADS,
};
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, Pierces, Talent,
    TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
};

/// Viper: ranged agility hero at Dota 7.42's numbers.
/// Attack animation backswing is 1.0s (Liquipedia *Viper*: 0.33 + 1.0).
pub const VIPER: UnitDef = UnitDef {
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
    attack_backswing: 1000,
    projectile_speed: Some(DATA.projectile_speed),
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: VIPER_TURN_RATE_BRADS,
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

const _: () = assert!(!DATA.melee, "Viper is ranged");

/// Viper's talents, in his script's order (left of each tier first).
pub const VIPER_TALENTS: TalentTree = [
    Talent::CorrosiveSkinDps,
    Talent::ViperStrikeDuration,
    Talent::PoisonAttackPct,
    Talent::NethertoxinDps,
    Talent::PredatorDamage,
    Talent::ViperStrikeDps,
    Talent::ViperStrikeCost,
    Talent::NethertoxinRadius,
];

const _: () = {
    let mut at = 0;
    while at < VIPER_TALENTS.len() {
        assert!(
            str_eq(VIPER_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Viper's hero row: his body, five slotted abilities (including Scepter-granted Nose Dive),
/// Predator innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::VIPER,
    key: "npc_dota_hero_viper",

    unit: &VIPER,
    abilities: &[
        AbilityId::POISON_ATTACK,
        AbilityId::NETHERTOXIN,
        AbilityId::CORROSIVE_SKIN,
        AbilityId::NOSE_DIVE,
        AbilityId::VIPER_STRIKE,
    ],
    innate: Some(AbilityId::PREDATOR),
    talents: Some(&VIPER_TALENTS),
};

pub const POISON_ATTACK: AbilityDef = AbilityDef {
    id: AbilityId::POISON_ATTACK,
    key: VIPER_POISON_ATTACK.key,

    aim: Aim::Unit,
    max_level: VIPER_POISON_ATTACK.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &POISON_ATTACK_MANA,
    cooldown: &[0],
    range: POISON_ATTACK_RANGE,
    point: 0,
    pierces: Pierces::No,
    procs_magic_stick: false,
    alt_cast: true,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&VIPER_POISON_ATTACK)
}
.with_attack_windup();

pub const NETHERTOXIN: AbilityDef = AbilityDef {
    id: AbilityId::NETHERTOXIN,
    key: VIPER_NETHERTOXIN.key,

    aim: Aim::Point,
    max_level: VIPER_NETHERTOXIN.max_level,
    passive: false,
    mana: &NETHERTOXIN_MANA,
    cooldown: &NETHERTOXIN_COOLDOWN,
    range: NETHERTOXIN_RANGE,
    point: NETHERTOXIN_CAST_POINT_MS,
    pierces: Pierces::No,
    ..imported_facts(&VIPER_NETHERTOXIN)
};

pub const CORROSIVE_SKIN: AbilityDef = AbilityDef {
    id: AbilityId::CORROSIVE_SKIN,
    key: VIPER_CORROSIVE_SKIN.key,

    max_level: VIPER_CORROSIVE_SKIN.max_level,
    ..imported_facts(&VIPER_CORROSIVE_SKIN)
};

pub const NOSE_DIVE: AbilityDef = AbilityDef {
    id: AbilityId::NOSE_DIVE,
    key: VIPER_NOSE_DIVE.key,

    aim: Aim::Point,
    max_level: VIPER_NOSE_DIVE.max_level,
    passive: false,
    mana: &NOSE_DIVE_MANA,
    cooldown: &NOSE_DIVE_COOLDOWN,
    range: NOSE_DIVE_RANGE,
    point: NOSE_DIVE_CAST_POINT_MS,
    root_disables: true,
    pierces: Pierces::No,
    granted_by_scepter: true,
    ..imported_facts(&VIPER_NOSE_DIVE)
};

pub const PREDATOR: AbilityDef = AbilityDef {
    id: AbilityId::PREDATOR,
    key: VIPER_PREDATOR.key,

    max_level: VIPER_PREDATOR.max_level,
    ..imported_facts(&VIPER_PREDATOR)
};

pub const VIPER_STRIKE: AbilityDef = AbilityDef {
    id: AbilityId::VIPER_STRIKE,
    key: VIPER_VIPER_STRIKE.key,

    aim: Aim::Unit,
    max_level: VIPER_VIPER_STRIKE.max_level,
    passive: false,
    ultimate: VIPER_VIPER_STRIKE.ultimate,
    at_an_enemy: true,
    mana: &VIPER_STRIKE_MANA,
    cooldown: &VIPER_STRIKE_COOLDOWN,
    range: VIPER_STRIKE_RANGE,
    point: VIPER_STRIKE_CAST_POINT_MS,
    pierces: Pierces::Yes,
    block: BlockTiming::Impact,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&VIPER_VIPER_STRIKE)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (
            &VIPER_POISON_ATTACK,
            Behavior::UNIT_TARGET
                .and(Behavior::AUTOCAST)
                .and(Behavior::ATTACK),
        ),
        (&VIPER_NETHERTOXIN, Behavior::POINT.and(Behavior::AOE)),
        (&VIPER_CORROSIVE_SKIN, Behavior::PASSIVE),
        (
            &VIPER_NOSE_DIVE,
            Behavior::POINT
                .and(Behavior::AOE)
                .and(Behavior::ROOT_DISABLES),
        ),
        (&VIPER_PREDATOR, Behavior::PASSIVE.and(Behavior::INNATE_UI)),
        (&VIPER_VIPER_STRIKE, Behavior::UNIT_TARGET),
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
    assert!(matches!(VIPER_POISON_ATTACK.pierces_immunity, Some(false)));
    assert!(matches!(
        VIPER_POISON_ATTACK.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        VIPER_POISON_ATTACK
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(matches!(VIPER_NETHERTOXIN.pierces_immunity, Some(false)));
    assert!(matches!(VIPER_CORROSIVE_SKIN.breakable, Some(true)));
    assert!(matches!(VIPER_PREDATOR.breakable, Some(true)));
    assert!(VIPER_PREDATOR.innate);
    assert!(matches!(VIPER_VIPER_STRIKE.pierces_immunity, Some(true)));
};
