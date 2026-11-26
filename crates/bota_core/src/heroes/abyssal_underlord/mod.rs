//! Underlord (`npc_dota_hero_abyssal_underlord`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::ability::TargetFilter;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef};

pub const ABYSSAL_UNDERLORD: UnitDef =
    unit_from_hero_data(&data::NPC_DOTA_HERO_ABYSSAL_UNDERLORD, 650);

pub const FIRESTORM: AbilityDef =
    ability_from_data(AbilityId::FIRESTORM, &data::ABYSSAL_UNDERLORD_FIRESTORM)
        .with_point_or_unit(true)
        .with_at_an_enemy(false)
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true));
pub const PIT_OF_MALICE: AbilityDef = ability_from_data(
    AbilityId::PIT_OF_MALICE,
    &data::ABYSSAL_UNDERLORD_PIT_OF_MALICE,
);
pub const ATROPHY_AURA: AbilityDef = ability_from_data(
    AbilityId::ATROPHY_AURA,
    &data::ABYSSAL_UNDERLORD_ATROPHY_AURA,
);
pub const DARK_PORTAL: AbilityDef =
    ability_from_data(AbilityId::DARK_PORTAL, &data::ABYSSAL_UNDERLORD_DARK_PORTAL);
pub const RAID_BOSS: AbilityDef =
    ability_from_data(AbilityId::RAID_BOSS, &data::ABYSSAL_UNDERLORD_RAID_BOSS)
        .with_max_level(1)
        .with_granted_at(1);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ABYSSAL_UNDERLORD,
    key: "npc_dota_hero_abyssal_underlord",
    unit: &ABYSSAL_UNDERLORD,
    abilities: &[
        AbilityId::FIRESTORM,
        AbilityId::PIT_OF_MALICE,
        AbilityId::ATROPHY_AURA,
        AbilityId::DARK_PORTAL,
        AbilityId::RAID_BOSS,
    ],
    innate: Some(AbilityId::RAID_BOSS),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        per_source: true,
        ..dispellable_debuff(
            EffectId::FIRESTORM_BURN.0,
            "modifier_abyssal_underlord_firestorm_burn",
        )
    },
    dispellable_debuff(
        EffectId::PIT_OF_MALICE_ROOT.0,
        "modifier_abyssal_underlord_pit_of_malice_ensare",
    ),
    dispellable_debuff(
        EffectId::PIT_OF_MALICE_SLOW.0,
        "modifier_abyssal_underlord_pit_of_malice_slow",
    ),
    EffectDef {
        per_source: true,
        ..debuff(
            EffectId::ATROPHY_AURA_DEBUFF.0,
            "modifier_abyssal_underlord_atrophy_aura_effect",
        )
    },
    buff(
        EffectId::ATROPHY_AURA_DAMAGE.0,
        "modifier_abyssal_underlord_atrophy_aura_dmg_buff_counter",
    ),
    buff(EffectId::RAID_BOSS_BUFF.0, "modifier_underlord_portal_buff"),
    buff(
        EffectId::RAID_BOSS_BARRIER.0,
        "modifier_underlord_portal_barrier",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        FIRESTORM,
        PIT_OF_MALICE,
        ATROPHY_AURA,
        DARK_PORTAL,
        RAID_BOSS,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ABYSSAL_UNDERLORD,
    ability_data: data::ABILITY_ROWS,
};
