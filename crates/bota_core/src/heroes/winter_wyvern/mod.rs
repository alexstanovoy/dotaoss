//! Winter Wyvern (`npc_dota_hero_winter_wyvern`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting, gathered};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const WINTER_WYVERN: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_WINTER_WYVERN, 550);

pub const ARCTIC_BURN: AbilityDef =
    ability_from_data(AbilityId::ARCTIC_BURN, &data::WINTER_WYVERN_ARCTIC_BURN);

pub const SPLINTER_BLAST: AbilityDef = ability_from_data(
    AbilityId::SPLINTER_BLAST,
    &data::WINTER_WYVERN_SPLINTER_BLAST,
)
.with_block(BlockTiming::Impact);

pub const COLD_EMBRACE: AbilityDef =
    ability_from_data(AbilityId::COLD_EMBRACE, &data::WINTER_WYVERN_COLD_EMBRACE).with_cast_range(
        CastRange::EddaLevels(data::WINTER_WYVERN_COLD_EMBRACE.cast_range),
    );

pub const ELDWURMS_EDDA: AbilityDef =
    ability_from_data(AbilityId::ELDWURMS_EDDA, &data::WINTER_WYVERN_ELDWURMS_EDDA);

pub const WINTERS_CURSE: AbilityDef =
    ability_from_data(AbilityId::WINTERS_CURSE, &data::WINTER_WYVERN_WINTERS_CURSE)
        .with_block(BlockTiming::Cast);

pub const ABILITIES: &[AbilityDef] = &[
    ARCTIC_BURN,
    SPLINTER_BLAST,
    COLD_EMBRACE,
    WINTERS_CURSE,
    ELDWURMS_EDDA,
];

/// Whether Eldwurm's Edda can enhance this basic ability.
pub fn edda_can_upgrade(id: AbilityId) -> bool {
    crate::ability_def(id).is_some_and(|def| {
        !def.ultimate
            && !def.hidden
            && def.max_level > 1
            && def.granted_at.is_none()
            && !def.granted_by_shard
            && !def.granted_by_scepter
            && !crate::is_hero_innate(id)
    })
}

pub const EFFECTS: &[EffectDef] = &[
    buff(
        EffectId::ARCTIC_BURN_FLIGHT.0,
        "modifier_winter_wyvern_arctic_burn_flight",
    ),
    dispellable_debuff(
        EffectId::ARCTIC_BURN_SLOW.0,
        "modifier_winter_wyvern_arctic_burn_slow",
    ),
    dispellable_debuff(
        EffectId::SPLINTER_BLAST_SLOW.0,
        "modifier_winter_wyvern_splinter_blast_slow",
    ),
    buff(
        EffectId::COLD_EMBRACE.0,
        "modifier_winter_wyvern_cold_embrace",
    ),
    fleeting(
        EffectId::COLD_EMBRACE_DAMAGE_BUFF.0,
        "modifier_winter_wyvern_cold_embrace_damage_buff",
    ),
    debuff(
        EffectId::WINTERS_CURSE_AURA.0,
        "modifier_winter_wyvern_winters_curse_aura",
    ),
    debuff(
        EffectId::WINTERS_CURSE_TAUNT.0,
        "modifier_winter_wyvern_winters_curse",
    ),
    gathered(
        EffectId::ELDWURMS_EDDA.0,
        "modifier_winter_wyvern_eldwurms_edda",
    ),
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::WINTER_WYVERN,
    key: data::NPC_DOTA_HERO_WINTER_WYVERN.key,
    unit: &WINTER_WYVERN,
    abilities: &[
        AbilityId::ARCTIC_BURN,
        AbilityId::SPLINTER_BLAST,
        AbilityId::COLD_EMBRACE,
        AbilityId::WINTERS_CURSE,
        AbilityId::ELDWURMS_EDDA,
    ],
    innate: Some(AbilityId::ELDWURMS_EDDA),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_WINTER_WYVERN,
    ability_data: data::ABILITY_ROWS,
};
