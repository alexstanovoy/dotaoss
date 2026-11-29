//! What Riki is made of: his body, his five abilities, his talent tree and the hero row.

use bota_proto::{AbilityId, Aim, Attributes, HeroId};

use super::data::{
    NPC_DOTA_HERO_RIKI as DATA, RIKI_BACKSTAB, RIKI_BLINK_STRIKE, RIKI_INNATE_BACKSTAB,
    RIKI_SMOKE_SCREEN, RIKI_TRICKS_OF_THE_TRADE,
};
use super::numbers::{
    BLINK_STRIKE_CAST_POINT_MS, BLINK_STRIKE_COOLDOWN, BLINK_STRIKE_MANA, BLINK_STRIKE_RANGE,
    RIKI_TURN_RATE_BRADS, SMOKE_SCREEN_CAST_POINT_MS, SMOKE_SCREEN_COOLDOWN, SMOKE_SCREEN_MANA,
    SMOKE_SCREEN_RANGE, TRICKS_OF_THE_TRADE_CAST_POINT_MS, TRICKS_OF_THE_TRADE_CHANNEL_TICKS,
    TRICKS_OF_THE_TRADE_COOLDOWN, TRICKS_OF_THE_TRADE_MANA, TRICKS_OF_THE_TRADE_RANGE,
};
use crate::CastRange;
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, ModifierKind, Pierces,
    Talent, TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
};

/// Riki: melee agility hero at Dota 7.42's numbers (`BAT` 1.70s, `BaseAttackSpeed` 90).
/// Attack animation backswing is 0.30s (Liquipedia *Riki*: 0.30 + 0.30).
pub const RIKI: UnitDef = UnitDef {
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
    attack_backswing: 300,
    projectile_speed: None,
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: RIKI_TURN_RATE_BRADS,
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
    innate: &[ModifierKind::RikiInnateBackstab],
    ..HERO
};

const _: () = assert!(DATA.melee, "Riki attacks in melee by default");
const _: () = assert!(
    DATA.base_attack_speed == 90,
    "Riki 7.42 BaseAttackSpeed is 90"
);

/// Riki's talents, in his script's order (left of each tier first).
pub const RIKI_TALENTS: TalentTree = [
    Talent::CloakAndDaggerMoveSpeed,
    Talent::SmokeScreenRadius,
    Talent::SmokeScreenCooldown,
    Talent::TricksOfTheTradeDamage,
    Talent::BlinkStrikeCooldown,
    Talent::BackstabMultiplier,
    Talent::BlinkStrikeCastRange,
    Talent::TricksOfTheTradeCooldown,
];

const _: () = {
    let mut at = 0;
    while at < RIKI_TALENTS.len() {
        assert!(
            str_eq(RIKI_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Riki's hero row: his body, four slotted abilities, Backstab innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::RIKI,
    key: "npc_dota_hero_riki",

    unit: &RIKI,
    abilities: &[
        AbilityId::SMOKE_SCREEN,
        AbilityId::BLINK_STRIKE,
        AbilityId::TRICKS_OF_THE_TRADE,
        AbilityId::CLOAK_AND_DAGGER,
    ],
    innate: Some(AbilityId::RIKI_INNATE_BACKSTAB),
    talents: Some(&RIKI_TALENTS),
};

pub const SMOKE_SCREEN: AbilityDef = AbilityDef {
    id: AbilityId::SMOKE_SCREEN,
    key: RIKI_SMOKE_SCREEN.key,

    aim: Aim::Point,
    max_level: RIKI_SMOKE_SCREEN.max_level,
    passive: false,
    mana: &SMOKE_SCREEN_MANA,
    cooldown: &SMOKE_SCREEN_COOLDOWN,
    range: SMOKE_SCREEN_RANGE,
    point: SMOKE_SCREEN_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Never,
    ..imported_facts(&RIKI_SMOKE_SCREEN)
};

pub const BLINK_STRIKE: AbilityDef = AbilityDef {
    id: AbilityId::BLINK_STRIKE,
    key: RIKI_BLINK_STRIKE.key,

    aim: Aim::Unit,
    max_level: RIKI_BLINK_STRIKE.max_level,
    passive: false,
    mana: &BLINK_STRIKE_MANA,
    cooldown: &BLINK_STRIKE_COOLDOWN,
    range: BLINK_STRIKE_RANGE[0],
    point: BLINK_STRIKE_CAST_POINT_MS,
    pierces: Pierces::Yes,
    block: BlockTiming::Cast,
    root_disables: true,
    targets: TargetFilter::HEROES_AND_BASIC,
    ..imported_facts(&RIKI_BLINK_STRIKE)
}
.with_cast_range(CastRange::Value(
    &super::data::RIKI_BLINK_STRIKE_V.ability_cast_range,
));

pub const TRICKS_OF_THE_TRADE: AbilityDef = AbilityDef {
    id: AbilityId::TRICKS_OF_THE_TRADE,
    key: RIKI_TRICKS_OF_THE_TRADE.key,

    aim: Aim::Point,
    max_level: RIKI_TRICKS_OF_THE_TRADE.max_level,
    passive: false,
    mana: &TRICKS_OF_THE_TRADE_MANA,
    cooldown: &TRICKS_OF_THE_TRADE_COOLDOWN,
    range: TRICKS_OF_THE_TRADE_RANGE,
    point: TRICKS_OF_THE_TRADE_CAST_POINT_MS,
    duration: TRICKS_OF_THE_TRADE_CHANNEL_TICKS,
    pierces: Pierces::Yes,
    block: BlockTiming::Never,
    targets: TargetFilter::HEROES_AND_BASIC,
    ..imported_facts(&RIKI_TRICKS_OF_THE_TRADE)
}
.with_cast_range(CastRange::Value(
    &super::data::RIKI_TRICKS_OF_THE_TRADE_V.ability_cast_range,
));

pub const CLOAK_AND_DAGGER: AbilityDef = AbilityDef {
    id: AbilityId::CLOAK_AND_DAGGER,
    key: RIKI_BACKSTAB.key,

    max_level: RIKI_BACKSTAB.max_level,
    ultimate: RIKI_BACKSTAB.ultimate,
    pierces: Pierces::Yes,
    ..imported_facts(&RIKI_BACKSTAB)
};

pub const RIKI_INNATE_BACKSTAB_DEF: AbilityDef = AbilityDef {
    id: AbilityId::RIKI_INNATE_BACKSTAB,
    key: RIKI_INNATE_BACKSTAB.key,

    max_level: RIKI_INNATE_BACKSTAB.max_level,
    ..imported_facts(&RIKI_INNATE_BACKSTAB)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (&RIKI_SMOKE_SCREEN, Behavior::POINT.and(Behavior::AOE)),
        (
            &RIKI_BLINK_STRIKE,
            Behavior::UNIT_TARGET.and(Behavior::ROOT_DISABLES),
        ),
        (
            &RIKI_TRICKS_OF_THE_TRADE,
            Behavior::POINT.and(Behavior::AOE).and(Behavior::CHANNELLED),
        ),
        (&RIKI_INNATE_BACKSTAB, Behavior::PASSIVE),
        (&RIKI_BACKSTAB, Behavior::PASSIVE),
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
    assert!(matches!(RIKI_SMOKE_SCREEN.pierces_immunity, Some(false)));
    assert!(matches!(RIKI_BLINK_STRIKE.pierces_immunity, Some(true)));
    assert!(matches!(
        RIKI_TRICKS_OF_THE_TRADE.pierces_immunity,
        Some(true)
    ));
    assert!(matches!(
        RIKI_TRICKS_OF_THE_TRADE.target_team,
        Some(TargetTeam::Friendly)
    ));
    assert!(
        RIKI_TRICKS_OF_THE_TRADE
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(RIKI_INNATE_BACKSTAB.innate);
    assert!(matches!(RIKI_INNATE_BACKSTAB.breakable, Some(true)));
    assert!(matches!(RIKI_BACKSTAB.breakable, Some(true)));
};
