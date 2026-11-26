//! Doom (`npc_dota_hero_doom_bringer`): Devour, Scorched Earth, Infernal Blade,
//! Doom, and Lvl? Pain (innate).

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, Pierces, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

pub const DOOM_BRINGER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_DOOM_BRINGER, 700);

pub const DEVOUR: AbilityDef = ability_from_data(AbilityId::DEVOUR, &data::DOOM_BRINGER_DEVOUR)
    .with_targets(TargetFilter::of(
        &[
            UnitKind::CreepMelee,
            UnitKind::CreepFlagbearer,
            UnitKind::CreepRanged,
            UnitKind::CreepSiege,
            UnitKind::CreepNeutral,
        ],
        false,
    ));

pub const SCORCHED_EARTH: AbilityDef = ability_from_data(
    AbilityId::SCORCHED_EARTH,
    &data::DOOM_BRINGER_SCORCHED_EARTH,
);

pub const INFERNAL_BLADE: AbilityDef = ability_from_data(
    AbilityId::INFERNAL_BLADE,
    &data::DOOM_BRINGER_INFERNAL_BLADE,
)
.with_attack_windup();

pub const DOOM: AbilityDef =
    ability_from_data(AbilityId::DOOM, &data::DOOM_BRINGER_DOOM).with_block(BlockTiming::Cast);

pub const LVL_PAIN: AbilityDef =
    ability_from_data(AbilityId::LVL_PAIN, &data::DOOM_BRINGER_LVL_PAIN).with_pierces(Pierces::No);

pub const ABILITIES: &[AbilityDef] = &[DEVOUR, SCORCHED_EARTH, INFERNAL_BLADE, DOOM, LVL_PAIN];

pub const EFFECTS: &[EffectDef] = &[
    buff(EffectId::DEVOUR.0, "modifier_doom_bringer_devour"),
    buff(
        EffectId::SCORCHED_EARTH.0,
        "modifier_doom_bringer_scorched_earth_effect",
    ),
    dispellable_debuff(
        EffectId::INFERNAL_BLADE_BURN.0,
        "modifier_doom_bringer_infernal_blade_burn",
    ),
    debuff(EffectId::DOOM.0, "modifier_doom_bringer_doom"),
    buff(
        EffectId::DOOM_AURA_SELF.0,
        "modifier_doom_bringer_doom_aura_self",
    ),
    EffectDef {
        per_source: true,
        ..dispellable_debuff(
            EffectId::LVL_PAIN_DEBUFF.0,
            "modifier_doom_bringer_lvl_pain_debuff",
        )
    },
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::DOOM_BRINGER,
    key: "npc_dota_hero_doom_bringer",
    unit: &DOOM_BRINGER,
    abilities: &[
        AbilityId::DEVOUR,
        AbilityId::SCORCHED_EARTH,
        AbilityId::INFERNAL_BLADE,
        AbilityId::DOOM,
        AbilityId::LVL_PAIN,
    ],
    innate: Some(AbilityId::LVL_PAIN),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_DOOM_BRINGER,
    ability_data: data::ABILITY_ROWS,
};
