//! Witch Doctor (`npc_dota_hero_witch_doctor`) at Dota 7.42's numbers.

pub mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{death_ward_interval_third_ms, maledict_burst_damage, paralyzing_cask_damage};
pub use kit::{
    DEATH_WARD, GRIS_GRIS, HERO_DEF, MALEDICT, PARALYZING_CASK, VOODOO_RESTORATION,
    VOODOO_SWITCHEROO, WITCH_DOCTOR, WITCH_DOCTOR_TALENTS,
};

use crate::EffectDef;
use crate::effect::{buff, debuff};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        PARALYZING_CASK,
        VOODOO_RESTORATION,
        MALEDICT,
        VOODOO_SWITCHEROO,
        GRIS_GRIS,
        DEATH_WARD,
    ],
    effects: &[
        buff(166, "modifier_voodoo_restoration_aura"),
        buff(167, "modifier_voodoo_restoration_heal"),
        EffectDef {
            ignore_status_resistance: true,
            ..debuff(168, "modifier_maledict")
        },
        buff(169, "modifier_witchdoctor_voodoo_switcheroo"),
        EffectDef {
            kept_through_death: true,
            ..buff(170, "modifier_item_grisgris_counter")
        },
    ],
    data: &data::NPC_DOTA_HERO_WITCH_DOCTOR,
    ability_data: data::ABILITY_ROWS,
};
