//! What Queen of Pain is made of: her body, her five abilities, her talent tree and the hero row.

use bota_proto::{AbilityId, Aim, Attributes, HeroId};

use super::data::{
    NPC_DOTA_HERO_QUEENOFPAIN as DATA, QUEENOFPAIN_BLINK, QUEENOFPAIN_SCREAM_OF_PAIN,
    QUEENOFPAIN_SHADOW_STRIKE, QUEENOFPAIN_SONIC_WAVE, QUEENOFPAIN_SUCCUBUS,
};
use super::numbers::{
    QOP_BLINK_CAST_POINT_MS, QOP_BLINK_COOLDOWN, QOP_BLINK_MANA, QOP_TURN_RATE_BRADS,
    SCREAM_OF_PAIN_CAST_POINT_MS, SCREAM_OF_PAIN_COOLDOWN, SCREAM_OF_PAIN_MANA,
    SHADOW_STRIKE_CAST_POINT_MS, SHADOW_STRIKE_COOLDOWN, SHADOW_STRIKE_MANA, SHADOW_STRIKE_RANGE,
    SONIC_WAVE_CAST_POINT_MS, SONIC_WAVE_COOLDOWN, SONIC_WAVE_MANA, SONIC_WAVE_RANGE,
};
use crate::CastRange;
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, ModifierKind, Pierces,
    Talent, TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
};

/// Queen of Pain: ranged intelligence hero at Dota 7.42's numbers (`BAT` 1.50s, `BaseAttackSpeed` 100).
/// Attack animation backswing is 0.41s (Liquipedia *Queen of Pain*: 0.56 + 0.41).
pub const QUEEN_OF_PAIN: UnitDef = UnitDef {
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
    attack_backswing: 410,
    projectile_speed: Some(DATA.projectile_speed),
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: QOP_TURN_RATE_BRADS,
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
    innate: &[ModifierKind::Succubus],
    ..HERO
};

const _: () = assert!(!DATA.melee, "Queen of Pain attacks at range by default");
const _: () = assert!(
    DATA.base_attack_speed == 100,
    "Queen of Pain 7.42 BaseAttackSpeed"
);

/// Queen of Pain's talents, in her script's order (left of each tier first).
pub const QUEEN_OF_PAIN_TALENTS: TalentTree = [
    Talent::Strength7,
    Talent::ShadowStrikeAttackSpeed,
    Talent::AttackDamage35,
    Talent::ShadowStrikeInterval,
    Talent::SonicWaveCooldown,
    Talent::ScreamOfPainDamage,
    Talent::SonicWaveDamage,
    Talent::QopBlinkCooldown,
];

const _: () = {
    let mut at = 0;
    while at < QUEEN_OF_PAIN_TALENTS.len() {
        assert!(
            str_eq(QUEEN_OF_PAIN_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Queen of Pain's hero row: her body, four slotted abilities, Succubus innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::QUEEN_OF_PAIN,
    key: "npc_dota_hero_queenofpain",

    unit: &QUEEN_OF_PAIN,
    abilities: &[
        AbilityId::SHADOW_STRIKE,
        AbilityId::QOP_BLINK,
        AbilityId::SCREAM_OF_PAIN,
        AbilityId::SONIC_WAVE,
    ],
    innate: Some(AbilityId::SUCCUBUS),
    talents: Some(&QUEEN_OF_PAIN_TALENTS),
};

pub const SHADOW_STRIKE: AbilityDef = AbilityDef {
    id: AbilityId::SHADOW_STRIKE,
    key: QUEENOFPAIN_SHADOW_STRIKE.key,

    aim: Aim::Unit,
    max_level: QUEENOFPAIN_SHADOW_STRIKE.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &SHADOW_STRIKE_MANA,
    cooldown: &SHADOW_STRIKE_COOLDOWN,
    range: SHADOW_STRIKE_RANGE[0],
    point: SHADOW_STRIKE_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Impact,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&QUEENOFPAIN_SHADOW_STRIKE)
}
.with_cast_range(CastRange::EddaLevels(
    super::data::QUEENOFPAIN_SHADOW_STRIKE.cast_range,
));

/// Queen of Pain's Blink: `OVERSHOOT` means casting past max range blinks max range immediately
/// without walking into range (`range: 0` for walk-in).
pub const QOP_BLINK: AbilityDef = AbilityDef {
    id: AbilityId::QOP_BLINK,
    key: QUEENOFPAIN_BLINK.key,

    aim: Aim::Point,
    max_level: QUEENOFPAIN_BLINK.max_level,
    passive: false,
    mana: &QOP_BLINK_MANA,
    cooldown: &QOP_BLINK_COOLDOWN,
    range: 0,
    point: QOP_BLINK_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Never,
    root_disables: true,
    ..imported_facts(&QUEENOFPAIN_BLINK)
};

pub const SCREAM_OF_PAIN: AbilityDef = AbilityDef {
    id: AbilityId::SCREAM_OF_PAIN,
    key: QUEENOFPAIN_SCREAM_OF_PAIN.key,

    aim: Aim::Own,
    max_level: QUEENOFPAIN_SCREAM_OF_PAIN.max_level,
    passive: false,
    mana: &SCREAM_OF_PAIN_MANA,
    cooldown: &SCREAM_OF_PAIN_COOLDOWN,
    range: 0,
    point: SCREAM_OF_PAIN_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Never,
    ..imported_facts(&QUEENOFPAIN_SCREAM_OF_PAIN)
};

pub const SONIC_WAVE: AbilityDef = AbilityDef {
    id: AbilityId::SONIC_WAVE,
    key: QUEENOFPAIN_SONIC_WAVE.key,

    aim: Aim::Point,
    max_level: QUEENOFPAIN_SONIC_WAVE.max_level,
    passive: false,
    ultimate: QUEENOFPAIN_SONIC_WAVE.ultimate,
    at_an_enemy: true,
    mana: &SONIC_WAVE_MANA,
    cooldown: &SONIC_WAVE_COOLDOWN,
    range: SONIC_WAVE_RANGE,
    point: SONIC_WAVE_CAST_POINT_MS,
    pierces: Pierces::Yes,
    block: BlockTiming::Never,
    ..imported_facts(&QUEENOFPAIN_SONIC_WAVE)
};

/// Queen of Pain's innate: Succubus, active from level 1, breakable.
pub const SUCCUBUS: AbilityDef = AbilityDef {
    id: AbilityId::SUCCUBUS,
    key: QUEENOFPAIN_SUCCUBUS.key,

    max_level: QUEENOFPAIN_SUCCUBUS.max_level,
    ..imported_facts(&QUEENOFPAIN_SUCCUBUS)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (&QUEENOFPAIN_SHADOW_STRIKE, Behavior::UNIT_TARGET),
        (
            &QUEENOFPAIN_BLINK,
            Behavior::POINT
                .and(Behavior::ROOT_DISABLES)
                .and(Behavior::OVERSHOOT),
        ),
        (&QUEENOFPAIN_SCREAM_OF_PAIN, Behavior::NO_TARGET),
        (
            &QUEENOFPAIN_SUCCUBUS,
            Behavior::PASSIVE.and(Behavior::INNATE_UI),
        ),
        (
            &QUEENOFPAIN_SONIC_WAVE,
            Behavior::DIRECTIONAL.and(Behavior::POINT),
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
        QUEENOFPAIN_SHADOW_STRIKE.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        QUEENOFPAIN_SHADOW_STRIKE.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        QUEENOFPAIN_SHADOW_STRIKE
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(matches!(
        QUEENOFPAIN_SCREAM_OF_PAIN.pierces_immunity,
        Some(false)
    ));
    assert!(matches!(
        QUEENOFPAIN_SONIC_WAVE.pierces_immunity,
        Some(true)
    ));
    assert!(QUEENOFPAIN_SUCCUBUS.innate);
    assert!(matches!(QUEENOFPAIN_SUCCUBUS.breakable, Some(true)));
};
