//! Death Prophet's body, abilities, talent tree, and hero definition.

use bota_proto::{AbilityId, Aim, Attributes, HeroId};

use super::data::{
    DEATH_PROPHET_CARRION_SWARM, DEATH_PROPHET_EXORCISM, DEATH_PROPHET_SILENCE,
    DEATH_PROPHET_SPIRIT_SIPHON, DEATH_PROPHET_WITCHCRAFT, NPC_DOTA_HERO_DEATH_PROPHET as DATA,
};
use super::numbers::{
    CRYPT_SWARM_CAST_POINT_MS, CRYPT_SWARM_COOLDOWN, CRYPT_SWARM_MANA, CRYPT_SWARM_RANGE,
    DEATH_PROPHET_TURN_RATE_BRADS, DP_SILENCE_CAST_POINT_MS, DP_SILENCE_COOLDOWN, DP_SILENCE_MANA,
    DP_SILENCE_RANGE, EXORCISM_CAST_POINT_MS, EXORCISM_COOLDOWN, EXORCISM_MANA,
    SPIRIT_SIPHON_CAST_POINT_MS, SPIRIT_SIPHON_COOLDOWN, SPIRIT_SIPHON_MANA, SPIRIT_SIPHON_RANGE,
};
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, ModifierKind, Pierces,
    Talent, TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
};

/// Death Prophet: ranged Universal hero at Dota 7.42's numbers (`BAT` 1.70s, `BaseAttackSpeed` 100).
/// Attack animation backswing is 0.56s (Liquipedia *Death Prophet*: 0.5 + 0.56).
pub const DEATH_PROPHET: UnitDef = UnitDef {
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
    projectile_speed: Some(DATA.projectile_speed),
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: DEATH_PROPHET_TURN_RATE_BRADS,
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
    innate: &[ModifierKind::Witchcraft],
    ..HERO
};

const _: () = assert!(!DATA.melee, "Death Prophet attacks at range by default");
const _: () = assert!(DATA.primary.is_none(), "Death Prophet is Universal");
const _: () = assert!(
    DATA.base_attack_speed == 100,
    "Death Prophet 7.42 BaseAttackSpeed"
);

/// Death Prophet's talents, in her script's order (left of each tier first).
pub const DEATH_PROPHET_TALENTS: TalentTree = [
    Talent::Hp200,
    Talent::AttackDamage20,
    Talent::SpiritSiphonChargeRestore,
    Talent::SilenceAoe,
    Talent::CryptSwarmDamage,
    Talent::ExorcismSpirits,
    Talent::WitchcraftSpirit,
    Talent::ExorcismUnslowable,
];

const _: () = {
    let mut at = 0;
    while at < DEATH_PROPHET_TALENTS.len() {
        assert!(
            str_eq(DEATH_PROPHET_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Death Prophet's hero row: her body, four slotted abilities, Witchcraft innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::DEATH_PROPHET,
    key: "npc_dota_hero_death_prophet",
    unit: &DEATH_PROPHET,
    abilities: &[
        AbilityId::CRYPT_SWARM,
        AbilityId::SILENCE,
        AbilityId::SPIRIT_SIPHON,
        AbilityId::EXORCISM,
    ],
    innate: Some(AbilityId::WITCHCRAFT),
    talents: Some(&DEATH_PROPHET_TALENTS),
};

pub const CRYPT_SWARM: AbilityDef = AbilityDef {
    id: AbilityId::CRYPT_SWARM,
    key: DEATH_PROPHET_CARRION_SWARM.key,
    aim: Aim::Point,
    point_or_unit: true,
    max_level: DEATH_PROPHET_CARRION_SWARM.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &CRYPT_SWARM_MANA,
    cooldown: &CRYPT_SWARM_COOLDOWN,
    range: CRYPT_SWARM_RANGE,
    point: CRYPT_SWARM_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Never,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&DEATH_PROPHET_CARRION_SWARM)
};

pub const SILENCE: AbilityDef = AbilityDef {
    id: AbilityId::SILENCE,
    key: DEATH_PROPHET_SILENCE.key,
    aim: Aim::Point,
    max_level: DEATH_PROPHET_SILENCE.max_level,
    passive: false,
    mana: &DP_SILENCE_MANA,
    cooldown: &DP_SILENCE_COOLDOWN,
    range: DP_SILENCE_RANGE,
    point: DP_SILENCE_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Never,
    ..imported_facts(&DEATH_PROPHET_SILENCE)
};

pub const SPIRIT_SIPHON: AbilityDef = AbilityDef {
    id: AbilityId::SPIRIT_SIPHON,
    key: DEATH_PROPHET_SPIRIT_SIPHON.key,
    aim: Aim::Unit,
    max_level: DEATH_PROPHET_SPIRIT_SIPHON.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &SPIRIT_SIPHON_MANA,
    cooldown: &SPIRIT_SIPHON_COOLDOWN,
    range: SPIRIT_SIPHON_RANGE,
    point: SPIRIT_SIPHON_CAST_POINT_MS,
    pierces: Pierces::Yes,
    block: BlockTiming::Cast,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&DEATH_PROPHET_SPIRIT_SIPHON)
};

pub const WITCHCRAFT: AbilityDef = AbilityDef {
    id: AbilityId::WITCHCRAFT,
    key: DEATH_PROPHET_WITCHCRAFT.key,
    max_level: DEATH_PROPHET_WITCHCRAFT.max_level,
    ..imported_facts(&DEATH_PROPHET_WITCHCRAFT)
};

pub const EXORCISM: AbilityDef = AbilityDef {
    id: AbilityId::EXORCISM,
    key: DEATH_PROPHET_EXORCISM.key,
    aim: Aim::Own,
    max_level: DEATH_PROPHET_EXORCISM.max_level,
    passive: false,
    ultimate: DEATH_PROPHET_EXORCISM.ultimate,
    mana: &EXORCISM_MANA,
    cooldown: &EXORCISM_COOLDOWN,
    range: 0,
    point: EXORCISM_CAST_POINT_MS,
    pierces: Pierces::Yes,
    block: BlockTiming::Never,
    ..imported_facts(&DEATH_PROPHET_EXORCISM)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (
            &DEATH_PROPHET_CARRION_SWARM,
            Behavior::UNIT_TARGET.and(Behavior::POINT),
        ),
        (&DEATH_PROPHET_SILENCE, Behavior::AOE.and(Behavior::POINT)),
        (&DEATH_PROPHET_SPIRIT_SIPHON, Behavior::UNIT_TARGET),
        (&DEATH_PROPHET_WITCHCRAFT, Behavior::PASSIVE),
        (&DEATH_PROPHET_EXORCISM, Behavior::NO_TARGET),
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
        DEATH_PROPHET_CARRION_SWARM.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        DEATH_PROPHET_CARRION_SWARM.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        DEATH_PROPHET_CARRION_SWARM
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(matches!(
        DEATH_PROPHET_SILENCE.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        DEATH_PROPHET_SPIRIT_SIPHON.pierces_immunity,
        Some(true)
    ));
    assert!(matches!(
        DEATH_PROPHET_SPIRIT_SIPHON.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        DEATH_PROPHET_SPIRIT_SIPHON
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(DEATH_PROPHET_WITCHCRAFT.innate);
    assert!(matches!(DEATH_PROPHET_WITCHCRAFT.breakable, Some(true)));
    assert!(matches!(
        DEATH_PROPHET_EXORCISM.pierces_immunity,
        Some(true)
    ));
};
