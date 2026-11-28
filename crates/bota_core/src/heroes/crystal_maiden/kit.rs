//! What Crystal Maiden is made of: her body, her abilities, her talent tree, her clone unit,
//! and her hero row.

use bota_proto::{AbilityId, Aim, Attributes, HeroId, UnitKind};

use super::data::{
    CRYSTAL_MAIDEN_BRILLIANCE_AURA, CRYSTAL_MAIDEN_CRYSTAL_CLONE, CRYSTAL_MAIDEN_CRYSTAL_NOVA,
    CRYSTAL_MAIDEN_FREEZING_FIELD, CRYSTAL_MAIDEN_FREEZING_FIELD_STOP, CRYSTAL_MAIDEN_FROSTBITE,
    CRYSTAL_MAIDEN_GLACIAL_GUARD, NPC_DOTA_HERO_CRYSTAL_MAIDEN as DATA,
};
use super::numbers::{
    CRYSTAL_CLONE_COOLDOWN, CRYSTAL_CLONE_HEALTH, CRYSTAL_CLONE_MANA,
    CRYSTAL_MAIDEN_TURN_RATE_BRADS, CRYSTAL_NOVA_CAST_POINT_MS, CRYSTAL_NOVA_COOLDOWN,
    CRYSTAL_NOVA_MANA, CRYSTAL_NOVA_RANGE, FREEZING_FIELD_CAST_POINT_MS,
    FREEZING_FIELD_CHANNEL_TICKS, FREEZING_FIELD_COOLDOWN, FREEZING_FIELD_MANA,
    FREEZING_FIELD_STOP_COOLDOWN, FROSTBITE_CAST_POINT_MS, FROSTBITE_COOLDOWN, FROSTBITE_MANA,
    FROSTBITE_RANGE,
};
use crate::CastRange;
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::{BARE_UNIT, NO_GROWTH};
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, GoldRange, Growth, HERO, HeroDef, Pierces,
    Talent, TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
};

/// Crystal Maiden: ranged intelligence hero at Dota 7.42's numbers.
/// Attack animation backswing is 0.55s (Liquipedia *Crystal Maiden*: 0.45 + 0.55).
pub const CRYSTAL_MAIDEN: UnitDef = UnitDef {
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
    attack_backswing: 550,
    projectile_speed: Some(DATA.projectile_speed),
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: CRYSTAL_MAIDEN_TURN_RATE_BRADS,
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

/// Attackable, spell-targetable frozen clone statue spawned by Aghanim's Shard Crystal Clone.
pub static CRYSTAL_CLONE_UNIT: UnitDef = UnitDef {
    kind: UnitKind::CreepMelee,
    max_hp: CRYSTAL_CLONE_HEALTH,
    collision: 24,
    bound: 24,
    forced_move_immune: true,
    bounty_gold: GoldRange::ZERO,
    ..BARE_UNIT
};

const _: () = assert!(!DATA.melee, "Crystal Maiden is ranged");

/// Crystal Maiden's talents, in her script's order (left of each tier first).
pub const CRYSTAL_MAIDEN_TALENTS: TalentTree = [
    Talent::Intelligence12,
    Talent::Hp200,
    Talent::CrystalNovaCooldown,
    Talent::FrostbiteCastRange,
    Talent::FreezingFieldDamage,
    Talent::GlacialGuardManaMultiplier,
    Talent::CrystalNovaDamage,
    Talent::FrostbiteDuration,
];

const _: () = {
    let mut at = 0;
    while at < CRYSTAL_MAIDEN_TALENTS.len() {
        assert!(
            str_eq(CRYSTAL_MAIDEN_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Crystal Maiden's hero row: her body, slotted abilities (including Shard-granted Crystal Clone
/// and Stop Freezing Field), Glacial Guard innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::CRYSTAL_MAIDEN,
    key: "npc_dota_hero_crystal_maiden",

    unit: &CRYSTAL_MAIDEN,
    abilities: &[
        AbilityId::CRYSTAL_NOVA,
        AbilityId::FROSTBITE,
        AbilityId::BRILLIANCE_AURA,
        AbilityId::CRYSTAL_CLONE,
        AbilityId::FREEZING_FIELD,
        AbilityId::FREEZING_FIELD_STOP,
    ],
    innate: Some(AbilityId::GLACIAL_GUARD),
    talents: Some(&CRYSTAL_MAIDEN_TALENTS),
};

pub const CRYSTAL_NOVA: AbilityDef = AbilityDef {
    id: AbilityId::CRYSTAL_NOVA,
    key: CRYSTAL_MAIDEN_CRYSTAL_NOVA.key,

    aim: Aim::Point,
    max_level: CRYSTAL_MAIDEN_CRYSTAL_NOVA.max_level,
    passive: false,
    mana: &CRYSTAL_NOVA_MANA,
    cooldown: &CRYSTAL_NOVA_COOLDOWN,
    range: CRYSTAL_NOVA_RANGE,
    point: CRYSTAL_NOVA_CAST_POINT_MS,
    pierces: Pierces::No,
    ..imported_facts(&CRYSTAL_MAIDEN_CRYSTAL_NOVA)
};

pub const FROSTBITE: AbilityDef = AbilityDef {
    id: AbilityId::FROSTBITE,
    key: CRYSTAL_MAIDEN_FROSTBITE.key,

    aim: Aim::Unit,
    max_level: CRYSTAL_MAIDEN_FROSTBITE.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &FROSTBITE_MANA,
    cooldown: &FROSTBITE_COOLDOWN,
    range: FROSTBITE_RANGE,
    point: FROSTBITE_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Cast,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&CRYSTAL_MAIDEN_FROSTBITE)
}
.with_cast_range(CastRange::Value(
    &super::data::CRYSTAL_MAIDEN_FROSTBITE_V.ability_cast_range,
));

pub const BRILLIANCE_AURA: AbilityDef = AbilityDef {
    id: AbilityId::BRILLIANCE_AURA,
    key: CRYSTAL_MAIDEN_BRILLIANCE_AURA.key,

    max_level: CRYSTAL_MAIDEN_BRILLIANCE_AURA.max_level,
    pierces: Pierces::Yes,
    ..imported_facts(&CRYSTAL_MAIDEN_BRILLIANCE_AURA)
};

pub const CRYSTAL_CLONE: AbilityDef = AbilityDef {
    id: AbilityId::CRYSTAL_CLONE,
    key: CRYSTAL_MAIDEN_CRYSTAL_CLONE.key,

    aim: Aim::Point,
    max_level: CRYSTAL_MAIDEN_CRYSTAL_CLONE.max_level,
    passive: false,
    immediate: true,
    ignores_channel: true,
    granted_by_shard: true,
    mana: &CRYSTAL_CLONE_MANA,
    cooldown: &CRYSTAL_CLONE_COOLDOWN,
    pierces: Pierces::No,
    ..imported_facts(&CRYSTAL_MAIDEN_CRYSTAL_CLONE)
};

pub const GLACIAL_GUARD: AbilityDef = AbilityDef {
    id: AbilityId::GLACIAL_GUARD,
    key: CRYSTAL_MAIDEN_GLACIAL_GUARD.key,

    max_level: CRYSTAL_MAIDEN_GLACIAL_GUARD.max_level,
    ..imported_facts(&CRYSTAL_MAIDEN_GLACIAL_GUARD)
};

pub const FREEZING_FIELD: AbilityDef = AbilityDef {
    id: AbilityId::FREEZING_FIELD,
    key: CRYSTAL_MAIDEN_FREEZING_FIELD.key,

    max_level: CRYSTAL_MAIDEN_FREEZING_FIELD.max_level,
    passive: false,
    ultimate: CRYSTAL_MAIDEN_FREEZING_FIELD.ultimate,
    mana: &FREEZING_FIELD_MANA,
    cooldown: &FREEZING_FIELD_COOLDOWN,
    point: FREEZING_FIELD_CAST_POINT_MS,
    duration: FREEZING_FIELD_CHANNEL_TICKS,
    pierces: Pierces::No,
    ..imported_facts(&CRYSTAL_MAIDEN_FREEZING_FIELD)
};

pub const FREEZING_FIELD_STOP: AbilityDef = AbilityDef {
    id: AbilityId::FREEZING_FIELD_STOP,
    key: CRYSTAL_MAIDEN_FREEZING_FIELD_STOP.key,

    max_level: CRYSTAL_MAIDEN_FREEZING_FIELD_STOP.max_level,
    passive: false,
    ultimate: CRYSTAL_MAIDEN_FREEZING_FIELD_STOP.ultimate,
    immediate: true,
    ignores_channel: true,
    mana: &[0],
    cooldown: &FREEZING_FIELD_STOP_COOLDOWN,
    pierces: Pierces::Yes,
    ..imported_facts(&CRYSTAL_MAIDEN_FREEZING_FIELD_STOP)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (
            &CRYSTAL_MAIDEN_CRYSTAL_NOVA,
            Behavior::POINT.and(Behavior::AOE),
        ),
        (&CRYSTAL_MAIDEN_FROSTBITE, Behavior::UNIT_TARGET),
        (&CRYSTAL_MAIDEN_BRILLIANCE_AURA, Behavior::PASSIVE),
        (
            &CRYSTAL_MAIDEN_CRYSTAL_CLONE,
            Behavior::POINT
                .and(Behavior::IGNORE_CHANNEL)
                .and(Behavior::IMMEDIATE),
        ),
        (&CRYSTAL_MAIDEN_GLACIAL_GUARD, Behavior::PASSIVE),
        (
            &CRYSTAL_MAIDEN_FREEZING_FIELD,
            Behavior::NO_TARGET.and(Behavior::CHANNELLED),
        ),
        (
            &CRYSTAL_MAIDEN_FREEZING_FIELD_STOP,
            Behavior::NO_TARGET.and(Behavior::IMMEDIATE),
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
        CRYSTAL_MAIDEN_CRYSTAL_NOVA.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        CRYSTAL_MAIDEN_FROSTBITE.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        CRYSTAL_MAIDEN_FROSTBITE.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        CRYSTAL_MAIDEN_FROSTBITE
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(matches!(
        CRYSTAL_MAIDEN_BRILLIANCE_AURA.pierces_immunity,
        Some(true)
    ));
    assert!(matches!(
        CRYSTAL_MAIDEN_FREEZING_FIELD.pierces_immunity,
        Some(false)
    ));
    assert!(CRYSTAL_MAIDEN_GLACIAL_GUARD.innate);
};
