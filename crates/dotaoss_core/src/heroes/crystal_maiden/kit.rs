//! What Crystal Maiden is made of: her body, her abilities, her talent tree, her clone unit,
//! and her hero row.

use dotaoss_proto::{AbilityId, Aim, Attributes, HeroId, UnitKind};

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
use crate::{
    AbilityData, AbilityDef, Behavior, BlockTiming, Growth, HERO, HeroDef, NO_GROWTH, Pierces,
    Talent, TalentTree, TargetFilter, TargetTeam, UnitDef, UnitTargets, fixed, per_tick_of,
};

/// Crystal Maiden: ranged intelligence hero at Dota 7.42's numbers.
/// Attack animation backswing is 0.55s (Liquipedia *Crystal Maiden*: 0.45 + 0.55).
pub const CRYSTAL_MAIDEN: UnitDef = hero_body!(
    550,
    Some(DATA.projectile_speed),
    CRYSTAL_MAIDEN_TURN_RATE_BRADS,
);

/// Attackable, spell-targetable frozen clone statue spawned by Aghanim's Shard Crystal Clone
/// (non-VPK unit — no `npc_units.txt` block exists; explicitly allowlisted in
/// `tools/no_hand_unitdefs.py`, using `HERO` hull `(27, 24)` verified live on build 7029).
pub static CRYSTAL_CLONE_UNIT: UnitDef = crate::unit::BARE_UNIT
    .with_template(crate::Template::Unit("npc_dota_hero_crystal_maiden"))
    .with_kind(UnitKind::CreepMelee)
    .with_max_hp(CRYSTAL_CLONE_HEALTH)
    .with_hull(
        crate::engine_constants::HULL_HERO.0,
        crate::engine_constants::HULL_HERO.1,
    )
    .with_forced_move_immune(true);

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
    behavior: (imported_facts(&CRYSTAL_MAIDEN_CRYSTAL_CLONE))
        .behavior
        .and(crate::Behavior::IMMEDIATE)
        .and(crate::Behavior::IGNORE_CHANNEL),
    id: AbilityId::CRYSTAL_CLONE,
    key: CRYSTAL_MAIDEN_CRYSTAL_CLONE.key,

    aim: Aim::Point,
    max_level: CRYSTAL_MAIDEN_CRYSTAL_CLONE.max_level,
    passive: false,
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
    behavior: (imported_facts(&CRYSTAL_MAIDEN_FREEZING_FIELD_STOP))
        .behavior
        .and(crate::Behavior::IMMEDIATE)
        .and(crate::Behavior::IGNORE_CHANNEL),
    id: AbilityId::FREEZING_FIELD_STOP,
    key: CRYSTAL_MAIDEN_FREEZING_FIELD_STOP.key,

    max_level: CRYSTAL_MAIDEN_FREEZING_FIELD_STOP.max_level,
    passive: false,
    ultimate: CRYSTAL_MAIDEN_FREEZING_FIELD_STOP.ultimate,
    mana: &[0],
    cooldown: &FREEZING_FIELD_STOP_COOLDOWN,
    pierces: Pierces::Yes,
    ..imported_facts(&CRYSTAL_MAIDEN_FREEZING_FIELD_STOP)
}
.with_bar(crate::BarRule::WhileEffectWithUpgrade(
    dotaoss_proto::EffectId::FREEZING_FIELD,
    crate::HeroUpgrade::Scepter,
));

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
