//! Arc Warden (`npc_dota_hero_arc_warden`), Dota 7.42a.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, CastRange, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const ARC_WARDEN: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_ARC_WARDEN, 540);

pub const FLUX: AbilityDef = ability_from_data(AbilityId::FLUX, &data::ARC_WARDEN_FLUX)
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Value(
        &data::ARC_WARDEN_FLUX_V.ability_cast_range,
    ));

pub const MAGNETIC_FIELD: AbilityDef =
    ability_from_data(AbilityId::MAGNETIC_FIELD, &data::ARC_WARDEN_MAGNETIC_FIELD);

pub const SPARK_WRAITH: AbilityDef =
    ability_from_data(AbilityId::SPARK_WRAITH, &data::ARC_WARDEN_SPARK_WRAITH);

pub const RUNIC_INFUSION: AbilityDef =
    ability_from_data(AbilityId::RUNIC_INFUSION, &data::ARC_WARDEN_RUNIC_INFUSION)
        .with_granted_at(1);

pub const TEMPEST_DOUBLE: AbilityDef =
    ability_from_data(AbilityId::TEMPEST_DOUBLE, &data::ARC_WARDEN_TEMPEST_DOUBLE).unstealable();

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ARC_WARDEN,
    key: data::NPC_DOTA_HERO_ARC_WARDEN.key,
    unit: &ARC_WARDEN,
    abilities: &[
        AbilityId::FLUX,
        AbilityId::MAGNETIC_FIELD,
        AbilityId::SPARK_WRAITH,
        AbilityId::RUNIC_INFUSION,
        AbilityId::TEMPEST_DOUBLE,
    ],
    innate: Some(AbilityId::RUNIC_INFUSION),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::FLUX_DEBUFF.0, "modifier_arc_warden_flux"),
    buff(
        EffectId::MAGNETIC_FIELD_BUFF.0,
        "modifier_arc_warden_magnetic_field",
    ),
    dispellable_debuff(
        EffectId::SPARK_WRAITH_SLOW.0,
        "modifier_arc_warden_spark_wraith_purge",
    ),
    debuff(
        EffectId::TEMPEST_DOUBLE_PENALTY.0,
        "modifier_arc_warden_tempest_double",
    ),
    gathered(
        EffectId::RUNIC_INFUSION_STACKS.0,
        "modifier_arc_warden_runic_infusion",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        FLUX,
        MAGNETIC_FIELD,
        SPARK_WRAITH,
        RUNIC_INFUSION,
        TEMPEST_DOUBLE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ARC_WARDEN,
    ability_data: data::ABILITY_ROWS,
};
