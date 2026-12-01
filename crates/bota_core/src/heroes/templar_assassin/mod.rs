//! Templar Assassin (`npc_dota_hero_templar_assassin`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::unit::BARE_UNIT;
use crate::{AbilityDef, EffectDef, GoldRange, HeroDef, HitCount, UnitDef};

pub const TEMPLAR_ASSASSIN: UnitDef =
    unit_from_hero_data(&data::NPC_DOTA_HERO_TEMPLAR_ASSASSIN, 510);

/// Templar Assassin's Psionic Trap ward (`npc_dota_templar_assassin_psionic_trap`).
/// Two fragile pips.
pub const PSIONIC_TRAP_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    max_hp: 8,
    day_vision: 250,
    night_vision: 250,
    collision: 0,
    bound: 24,
    bounty_gold: GoldRange::exactly(25),
    bounty_xp: 0,
    hit_count: Some(HitCount::pips(true)),
    ..BARE_UNIT
};

pub const REFRACTION: AbilityDef =
    ability_from_data(AbilityId::REFRACTION, &data::TEMPLAR_ASSASSIN_REFRACTION);
pub const MELD: AbilityDef = ability_from_data(AbilityId::MELD, &data::TEMPLAR_ASSASSIN_MELD);
pub const PSI_BLADES: AbilityDef =
    ability_from_data(AbilityId::PSI_BLADES, &data::TEMPLAR_ASSASSIN_PSI_BLADES);
pub const PSIONIC_TRAP_SPRING: AbilityDef =
    ability_from_data(AbilityId::PSIONIC_TRAP_SPRING, &data::TEMPLAR_ASSASSIN_TRAP)
        .with_hidden(false);
pub const PSIONIC_PROJECTION: AbilityDef = ability_from_data(
    AbilityId::PSIONIC_PROJECTION,
    &data::TEMPLAR_ASSASSIN_TRAP_TELEPORT,
)
.with_scepter(true)
.with_hidden(false);
pub const PSIONIC_TRAP: AbilityDef = ability_from_data(
    AbilityId::PSIONIC_TRAP,
    &data::TEMPLAR_ASSASSIN_PSIONIC_TRAP,
)
.with_cast_range(CastRange::Levels(
    data::TEMPLAR_ASSASSIN_PSIONIC_TRAP.cast_range,
));
pub const INNER_PEACE: AbilityDef =
    ability_from_data(AbilityId::INNER_PEACE, &data::TEMPLAR_ASSASSIN_INNER_PEACE)
        .with_max_level(1)
        .with_granted_at(1);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::TEMPLAR_ASSASSIN,
    key: "npc_dota_hero_templar_assassin",
    unit: &TEMPLAR_ASSASSIN,
    abilities: &[
        AbilityId::REFRACTION,
        AbilityId::MELD,
        AbilityId::PSI_BLADES,
        AbilityId::PSIONIC_TRAP_SPRING,
        AbilityId::PSIONIC_PROJECTION,
        AbilityId::PSIONIC_TRAP,
        AbilityId::INNER_PEACE,
    ],
    innate: Some(AbilityId::INNER_PEACE),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        stack: crate::StackPolicy::Multiple,
        ..buff(
            EffectId::REFRACTION_ABSORB.0,
            "modifier_templar_assassin_refraction_absorb",
        )
    },
    buff(
        EffectId::REFRACTION_DAMAGE.0,
        "modifier_templar_assassin_refraction_damage",
    ),
    buff(EffectId::MELD.0, "modifier_templar_assassin_meld"),
    EffectDef {
        stack: crate::StackPolicy::Multiple,
        ..debuff(
            EffectId::MELD_ARMOR.0,
            "modifier_templar_assassin_meld_armor",
        )
    },
    buff(
        EffectId::PSIONIC_TRAP_UNIT.0,
        "modifier_templar_assassin_trap",
    ),
    dispellable_debuff(
        EffectId::PSIONIC_TRAP_SLOW.0,
        "modifier_templar_assassin_trap_slow",
    ),
    buff(
        EffectId::INNER_PEACE.0,
        "modifier_templar_assassin_inner_peace",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        REFRACTION,
        MELD,
        PSI_BLADES,
        PSIONIC_TRAP_SPRING,
        PSIONIC_PROJECTION,
        PSIONIC_TRAP,
        INNER_PEACE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_TEMPLAR_ASSASSIN,
    ability_data: data::ABILITY_ROWS,
};
