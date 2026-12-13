//! What Sven is made of: his body, his five abilities, his talent tree and the hero row.

use dotaoss_proto::{AbilityId, Aim, Attributes, HeroId};

use super::data::{
    NPC_DOTA_HERO_SVEN as DATA, SVEN_GODS_STRENGTH, SVEN_GREAT_CLEAVE, SVEN_STORM_BOLT,
    SVEN_WARCRY, SVEN_WRATH_OF_GOD,
};
use super::numbers::{
    GODS_STRENGTH_CAST_POINT_MS, GODS_STRENGTH_COOLDOWN, GODS_STRENGTH_MANA,
    STORM_BOLT_CAST_POINT_MS, STORM_BOLT_COOLDOWN, STORM_BOLT_MANA, STORM_BOLT_RANGE,
    SVEN_TURN_RATE_BRADS, WARCRY_COOLDOWN, WARCRY_MANA, WARCRY_RADIUS,
};
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, ModifierKind, Pierces,
    Talent, TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
    stated_breakable,
};

/// Sven: melee strength hero at Dota 7.42's numbers (`BaseAttackSpeed` 110).
/// Attack animation backswing is 0.3s (Liquipedia *Sven*: 0.4 + 0.3).
pub const SVEN: UnitDef = hero_body!(300, None, SVEN_TURN_RATE_BRADS, &[ModifierKind::WrathOfGod]);

const _: () = assert!(DATA.melee, "Sven swings by hand: no projectile");
const _: () = assert!(DATA.base_attack_speed == 110, "Sven 7.42 BaseAttackSpeed");

/// Sven's talents, in his script's order (left of each tier first).
pub const SVEN_TALENTS: TalentTree = [
    Talent::GodsStrengthSlowResist,
    Talent::WarcryDuration,
    Talent::GreatCleaveDamage,
    Talent::GodsStrengthCooldown,
    Talent::WarcryArmor,
    Talent::StormHammerCooldown,
    Talent::StormHammerStun,
    Talent::GodsStrengthDamage,
];

const _: () = {
    let mut at = 0;
    while at < SVEN_TALENTS.len() {
        assert!(
            str_eq(SVEN_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Sven's hero row: his body, four slotted abilities, Wrath of God innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SVEN,
    key: "npc_dota_hero_sven",

    unit: &SVEN,
    abilities: &[
        AbilityId::STORM_BOLT,
        AbilityId::GREAT_CLEAVE,
        AbilityId::WARCRY,
        AbilityId::GODS_STRENGTH,
    ],
    innate: Some(AbilityId::WRATH_OF_GOD),
    talents: Some(&SVEN_TALENTS),
};

pub const STORM_BOLT: AbilityDef = AbilityDef {
    behavior: (imported_facts(&SVEN_STORM_BOLT))
        .behavior
        .and(crate::Behavior::ALT_CASTABLE),
    id: AbilityId::STORM_BOLT,
    key: SVEN_STORM_BOLT.key,

    aim: Aim::Unit,
    max_level: SVEN_STORM_BOLT.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &STORM_BOLT_MANA,
    cooldown: &STORM_BOLT_COOLDOWN,
    range: STORM_BOLT_RANGE,
    point: STORM_BOLT_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Impact,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&SVEN_STORM_BOLT)
};

pub const GREAT_CLEAVE: AbilityDef = AbilityDef {
    id: AbilityId::GREAT_CLEAVE,
    key: SVEN_GREAT_CLEAVE.key,

    max_level: SVEN_GREAT_CLEAVE.max_level,
    pierces: Pierces::Yes,
    ..imported_facts(&SVEN_GREAT_CLEAVE)
};

pub const WARCRY: AbilityDef = AbilityDef {
    id: AbilityId::WARCRY,
    key: SVEN_WARCRY.key,

    max_level: SVEN_WARCRY.max_level,
    passive: false,
    mana: &WARCRY_MANA,
    cooldown: &WARCRY_COOLDOWN,
    range: WARCRY_RADIUS,
    pierces: Pierces::Yes,
    ..imported_facts(&SVEN_WARCRY)
};

pub const GODS_STRENGTH: AbilityDef = AbilityDef {
    id: AbilityId::GODS_STRENGTH,
    key: SVEN_GODS_STRENGTH.key,

    max_level: SVEN_GODS_STRENGTH.max_level,
    passive: false,
    ultimate: SVEN_GODS_STRENGTH.ultimate,
    mana: &GODS_STRENGTH_MANA,
    cooldown: &GODS_STRENGTH_COOLDOWN,
    point: GODS_STRENGTH_CAST_POINT_MS,
    ..imported_facts(&SVEN_GODS_STRENGTH)
};

/// Sven's innate: Wrath of God, active from level 1 and breakable.
pub const WRATH_OF_GOD: AbilityDef = AbilityDef {
    id: AbilityId::WRATH_OF_GOD,
    key: SVEN_WRATH_OF_GOD.key,

    max_level: SVEN_WRATH_OF_GOD.max_level,
    ..imported_facts(&SVEN_WRATH_OF_GOD)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (&SVEN_STORM_BOLT, Behavior::UNIT_TARGET),
        (&SVEN_GREAT_CLEAVE, Behavior::PASSIVE),
        (&SVEN_WARCRY, Behavior::NO_TARGET),
        (&SVEN_GODS_STRENGTH, Behavior::NO_TARGET),
        (&SVEN_WRATH_OF_GOD, Behavior::PASSIVE),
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
    assert!(matches!(SVEN_STORM_BOLT.pierces_immunity, Some(false)));
    assert!(matches!(
        SVEN_STORM_BOLT.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        SVEN_STORM_BOLT
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(matches!(SVEN_GREAT_CLEAVE.pierces_immunity, Some(true)));
    assert!(stated_breakable(&SVEN_GREAT_CLEAVE));
    assert!(SVEN_WARCRY.behavior.has(Behavior::IMMEDIATE));
    assert!(SVEN_WRATH_OF_GOD.innate);
    assert!(stated_breakable(&SVEN_WRATH_OF_GOD));
};
