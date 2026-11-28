//! What Axe is made of: his body, his five abilities, his talent tree and the hero row.

use bota_proto::{AbilityId, Aim, Attributes, HeroId};

use super::data::{
    AXE_BATTLE_HUNGER, AXE_BERSERKERS_CALL, AXE_COUNTER_HELIX, AXE_CULLING_BLADE, AXE_ONE_MAN_ARMY,
    NPC_DOTA_HERO_AXE as DATA,
};
use super::numbers::{
    AXE_TURN_RATE_BRADS, BATTLE_HUNGER_CAST_POINT_MS, BATTLE_HUNGER_COOLDOWN, BATTLE_HUNGER_MANA,
    BATTLE_HUNGER_RANGE, BERSERKERS_CALL_CAST_POINT_MS, BERSERKERS_CALL_COOLDOWN,
    BERSERKERS_CALL_MANA, BERSERKERS_CALL_RADIUS, CULLING_BLADE_CAST_POINT_MS,
    CULLING_BLADE_COOLDOWN, CULLING_BLADE_MANA, CULLING_BLADE_RANGE, ONE_MAN_ARMY_LINGER_TICKS,
};
use crate::CastRange;
use crate::imported_facts;
use crate::item_data::str_eq;
use crate::unit::NO_GROWTH;
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, ModifierKind, Pierces,
    Talent, TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
    stated_breakable,
};

/// Axe: melee strength hero at Dota 7.42's numbers.
/// Attack animation backswing is 0.5s (Liquipedia *Axe*: 0.4 + 0.5).
pub const AXE: UnitDef = UnitDef {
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
    projectile_speed: None,
    armor: DATA.armor.int(),
    magic_resist_pct: DATA.magic_resist.int(),
    move_speed: DATA.move_speed,
    turn_rate: AXE_TURN_RATE_BRADS,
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
    innate: &[ModifierKind::OneManArmy {
        linger_ticks: ONE_MAN_ARMY_LINGER_TICKS,
    }],
    ..HERO
};

const _: () = assert!(DATA.melee, "Axe swings by hand: no projectile");

/// Axe's talents, in his script's order (left of each tier first).
pub const AXE_TALENTS: TalentTree = [
    Talent::BattleHungerMoveSpeed,
    Talent::CullingBladeBoostDuration,
    Talent::BerserkersCallArmor,
    Talent::BattleHungerDps,
    Talent::CounterHelixDamage,
    Talent::Strength15,
    Talent::CullingBladeDamage,
    Talent::BerserkersCallRadius,
];

const _: () = {
    let mut at = 0;
    while at < AXE_TALENTS.len() {
        assert!(
            str_eq(AXE_TALENTS[at].key(), DATA.talents[at]),
            "the script's tree"
        );
        at += 1;
    }
};

/// Axe's hero row: his body, four slotted abilities, One Man Army innate, and talents.
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::AXE,
    key: "npc_dota_hero_axe",

    unit: &AXE,
    abilities: &[
        AbilityId::BERSERKERS_CALL,
        AbilityId::BATTLE_HUNGER,
        AbilityId::COUNTER_HELIX,
        AbilityId::CULLING_BLADE,
    ],
    innate: Some(AbilityId::ONE_MAN_ARMY),
    talents: Some(&AXE_TALENTS),
};

pub const BERSERKERS_CALL: AbilityDef = AbilityDef {
    id: AbilityId::BERSERKERS_CALL,
    key: AXE_BERSERKERS_CALL.key,

    max_level: AXE_BERSERKERS_CALL.max_level,
    passive: false,
    mana: &BERSERKERS_CALL_MANA,
    cooldown: &BERSERKERS_CALL_COOLDOWN,
    range: BERSERKERS_CALL_RADIUS,
    point: BERSERKERS_CALL_CAST_POINT_MS,
    pierces: Pierces::Yes,
    ..imported_facts(&AXE_BERSERKERS_CALL)
};

pub const BATTLE_HUNGER: AbilityDef = AbilityDef {
    id: AbilityId::BATTLE_HUNGER,
    key: AXE_BATTLE_HUNGER.key,

    aim: Aim::Unit,
    max_level: AXE_BATTLE_HUNGER.max_level,
    passive: false,
    at_an_enemy: true,
    mana: &BATTLE_HUNGER_MANA,
    cooldown: &BATTLE_HUNGER_COOLDOWN,
    range: BATTLE_HUNGER_RANGE[0],
    point: BATTLE_HUNGER_CAST_POINT_MS,
    pierces: Pierces::No,
    block: BlockTiming::Cast,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&AXE_BATTLE_HUNGER)
}
.with_cast_range(CastRange::EddaLevels(
    super::data::AXE_BATTLE_HUNGER.cast_range,
));

pub const COUNTER_HELIX: AbilityDef = AbilityDef {
    id: AbilityId::COUNTER_HELIX,
    key: AXE_COUNTER_HELIX.key,

    max_level: AXE_COUNTER_HELIX.max_level,
    pierces: Pierces::Yes,
    ..imported_facts(&AXE_COUNTER_HELIX)
};

pub const CULLING_BLADE: AbilityDef = AbilityDef {
    id: AbilityId::CULLING_BLADE,
    key: AXE_CULLING_BLADE.key,

    aim: Aim::Unit,
    max_level: AXE_CULLING_BLADE.max_level,
    passive: false,
    ultimate: AXE_CULLING_BLADE.ultimate,
    at_an_enemy: true,
    mana: &CULLING_BLADE_MANA,
    cooldown: &CULLING_BLADE_COOLDOWN,
    range: CULLING_BLADE_RANGE,
    point: CULLING_BLADE_CAST_POINT_MS,
    pierces: Pierces::Yes,
    block: BlockTiming::Cast,
    targets: TargetFilter::ENEMY_HEROES_AND_BASIC,
    ..imported_facts(&AXE_CULLING_BLADE)
};

/// Axe's innate: One Man Army, active from level 1 and breakable.
pub const ONE_MAN_ARMY: AbilityDef = AbilityDef {
    id: AbilityId::ONE_MAN_ARMY,
    key: AXE_ONE_MAN_ARMY.key,

    max_level: AXE_ONE_MAN_ARMY.max_level,
    ..imported_facts(&AXE_ONE_MAN_ARMY)
};

/// Compile-time verification against imported Dota 7.42 hero script.
const _: () = {
    let aimed = [
        (&AXE_BERSERKERS_CALL, Behavior::NO_TARGET),
        (&AXE_BATTLE_HUNGER, Behavior::UNIT_TARGET),
        (&AXE_COUNTER_HELIX, Behavior::PASSIVE),
        (&AXE_CULLING_BLADE, Behavior::UNIT_TARGET),
        (&AXE_ONE_MAN_ARMY, Behavior::PASSIVE),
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
    assert!(matches!(AXE_BERSERKERS_CALL.pierces_immunity, Some(true)));
    assert!(matches!(AXE_BATTLE_HUNGER.pierces_immunity, Some(false)));
    assert!(matches!(
        AXE_BATTLE_HUNGER.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        AXE_BATTLE_HUNGER
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(matches!(AXE_COUNTER_HELIX.pierces_immunity, Some(true)));
    assert!(stated_breakable(&AXE_COUNTER_HELIX));
    assert!(matches!(AXE_CULLING_BLADE.pierces_immunity, Some(true)));
    assert!(matches!(
        AXE_CULLING_BLADE.target_team,
        Some(TargetTeam::Enemy)
    ));
    assert!(
        AXE_CULLING_BLADE
            .target_types
            .is(UnitTargets::HERO.and(UnitTargets::BASIC))
    );
    assert!(AXE_ONE_MAN_ARMY.innate);
    assert!(stated_breakable(&AXE_ONE_MAN_ARMY));
};
