//! What Witch Doctor is made of: his body, his abilities, his talent tree and the hero row.

use bota_proto::{AbilityId, Aim, Attributes, HeroId};

use super::data::{
    NPC_DOTA_HERO_WITCH_DOCTOR as DATA, WITCH_DOCTOR_DEATH_WARD, WITCH_DOCTOR_GRIS_GRIS,
    WITCH_DOCTOR_MALEDICT, WITCH_DOCTOR_PARALYZING_CASK, WITCH_DOCTOR_VOODOO_RESTORATION,
    WITCH_DOCTOR_VOODOO_SWITCHEROO,
};
use super::numbers::{
    DEATH_WARD_CAST_POINT_MS, DEATH_WARD_CHANNEL_TICKS, DEATH_WARD_COOLDOWN, DEATH_WARD_MANA,
    DEATH_WARD_RANGE, MALEDICT_CAST_POINT_MS, MALEDICT_COOLDOWN, MALEDICT_MANA, MALEDICT_RANGE,
    PARALYZING_CASK_CAST_POINT_MS, PARALYZING_CASK_COOLDOWN, PARALYZING_CASK_MANA,
    PARALYZING_CASK_RANGE, VOODOO_RESTORATION_MANA, VOODOO_RESTORATION_RADIUS,
    VOODOO_SWITCHEROO_CAST_POINT_MS, VOODOO_SWITCHEROO_COOLDOWN, VOODOO_SWITCHEROO_MANA,
    WITCH_DOCTOR_TURN_RATE_BRADS,
};
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, ModifierKind, Pierces,
    Talent, TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
};

/// Witch Doctor: ranged intelligence hero at Dota 7.42's numbers.
/// Attack animation backswing is 0.5s (Liquipedia *Witch Doctor*: 0.4 + 0.5).
pub const WITCH_DOCTOR: UnitDef = UnitDef {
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
    attack_backswing: 500,
    projectile_speed: Some(DATA.projectile_speed),
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: WITCH_DOCTOR_TURN_RATE_BRADS,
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
    innate: &[ModifierKind::GrisGrisCounter { gold: 0, since: 0 }],
    ..HERO
};

const _: () = assert!(!DATA.melee, "Witch Doctor is ranged");

/// Witch Doctor's talents, in his script's order (left of each tier first).
pub const WITCH_DOCTOR_TALENTS: TalentTree = [
    Talent::Hp175,
    Talent::VoodooRestorationMana,
    Talent::MaledictDuration,
    Talent::ParalyzingCaskCooldown,
    Talent::VoodooRestorationMaxHpHeal,
    Talent::MaledictSpread,
    Talent::DeathWardDamage,
    Talent::ParalyzingCaskBounces,
];

const _: () = {
    let mut at = 0;
    while at < WITCH_DOCTOR_TALENTS.len() {
        assert!(
            str_eq(WITCH_DOCTOR_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Witch Doctor's hero row: his body, five slotted abilities (including Shard-granted
/// Voodoo Switcheroo), Gris-Gris innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::WITCH_DOCTOR,
    key: "npc_dota_hero_witch_doctor",

    unit: &WITCH_DOCTOR,
    abilities: &[
        AbilityId::PARALYZING_CASK,
        AbilityId::VOODOO_RESTORATION,
        AbilityId::MALEDICT,
        AbilityId::VOODOO_SWITCHEROO,
        AbilityId::DEATH_WARD,
    ],
    innate: Some(AbilityId::GRIS_GRIS),
    talents: Some(&WITCH_DOCTOR_TALENTS),
};

pub const PARALYZING_CASK: AbilityDef = AbilityDef {
    id: AbilityId::PARALYZING_CASK,
    key: WITCH_DOCTOR_PARALYZING_CASK.key,

    aim: Aim::Unit,
    max_level: WITCH_DOCTOR_PARALYZING_CASK.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &PARALYZING_CASK_MANA,
    cooldown: &PARALYZING_CASK_COOLDOWN,
    range: PARALYZING_CASK_RANGE,
    point: PARALYZING_CASK_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Impact,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&WITCH_DOCTOR_PARALYZING_CASK)
};

pub const VOODOO_RESTORATION: AbilityDef = AbilityDef {
    id: AbilityId::VOODOO_RESTORATION,
    key: WITCH_DOCTOR_VOODOO_RESTORATION.key,

    max_level: WITCH_DOCTOR_VOODOO_RESTORATION.max_level,
    passive: false,
    immediate: true,
    ignores_channel: true,
    toggle: true,
    mana: &VOODOO_RESTORATION_MANA,
    cooldown: &[0],
    range: VOODOO_RESTORATION_RADIUS,
    pierces: Pierces::Yes,
    ..imported_facts(&WITCH_DOCTOR_VOODOO_RESTORATION)
};

pub const MALEDICT: AbilityDef = AbilityDef {
    id: AbilityId::MALEDICT,
    key: WITCH_DOCTOR_MALEDICT.key,

    aim: Aim::Point,
    max_level: WITCH_DOCTOR_MALEDICT.max_level,
    passive: false,
    mana: &MALEDICT_MANA,
    cooldown: &MALEDICT_COOLDOWN,
    range: MALEDICT_RANGE,
    point: MALEDICT_CAST_POINT_MS,
    pierces: Pierces::No,
    ..imported_facts(&WITCH_DOCTOR_MALEDICT)
};

pub const VOODOO_SWITCHEROO: AbilityDef = AbilityDef {
    id: AbilityId::VOODOO_SWITCHEROO,
    key: WITCH_DOCTOR_VOODOO_SWITCHEROO.key,

    max_level: WITCH_DOCTOR_VOODOO_SWITCHEROO.max_level,
    passive: false,
    mana: &VOODOO_SWITCHEROO_MANA,
    cooldown: &VOODOO_SWITCHEROO_COOLDOWN,
    point: VOODOO_SWITCHEROO_CAST_POINT_MS,
    pierces: Pierces::Yes,
    granted_by_shard: true,
    ..imported_facts(&WITCH_DOCTOR_VOODOO_SWITCHEROO)
};

pub const GRIS_GRIS: AbilityDef = AbilityDef {
    id: AbilityId::GRIS_GRIS,
    key: WITCH_DOCTOR_GRIS_GRIS.key,

    max_level: WITCH_DOCTOR_GRIS_GRIS.max_level,
    ..imported_facts(&WITCH_DOCTOR_GRIS_GRIS)
};

pub const DEATH_WARD: AbilityDef = AbilityDef {
    id: AbilityId::DEATH_WARD,
    key: WITCH_DOCTOR_DEATH_WARD.key,

    aim: Aim::Point,
    max_level: WITCH_DOCTOR_DEATH_WARD.max_level,
    passive: false,
    ultimate: WITCH_DOCTOR_DEATH_WARD.ultimate,
    mana: &DEATH_WARD_MANA,
    cooldown: &DEATH_WARD_COOLDOWN,
    range: DEATH_WARD_RANGE,
    point: DEATH_WARD_CAST_POINT_MS,
    duration: DEATH_WARD_CHANNEL_TICKS,
    pierces: Pierces::Yes,
    ..imported_facts(&WITCH_DOCTOR_DEATH_WARD)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (&WITCH_DOCTOR_PARALYZING_CASK, Behavior::UNIT_TARGET),
        (
            &WITCH_DOCTOR_VOODOO_RESTORATION,
            Behavior::NO_TARGET
                .and(Behavior::TOGGLE)
                .and(Behavior::IGNORE_CHANNEL),
        ),
        (&WITCH_DOCTOR_MALEDICT, Behavior::POINT.and(Behavior::AOE)),
        (&WITCH_DOCTOR_VOODOO_SWITCHEROO, Behavior::NO_TARGET),
        (&WITCH_DOCTOR_GRIS_GRIS, Behavior::PASSIVE),
        (
            &WITCH_DOCTOR_DEATH_WARD,
            Behavior::POINT.and(Behavior::CHANNELLED),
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
    assert!(matches!(
        WITCH_DOCTOR_PARALYZING_CASK.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        WITCH_DOCTOR_PARALYZING_CASK.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        WITCH_DOCTOR_PARALYZING_CASK
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(matches!(
        WITCH_DOCTOR_MALEDICT.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        WITCH_DOCTOR_DEATH_WARD.pierces_immunity,
        Some(true)
    ));
    assert!(WITCH_DOCTOR_GRIS_GRIS.innate);
};
