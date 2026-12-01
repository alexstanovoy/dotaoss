//! Slark (`npc_dota_hero_slark`) at Dota 7.42's numbers.

pub mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{dark_pact_pulse_damage, essence_shift_duration_ticks, pounce_step_per_tick};
pub use kit::{
    DARK_PACT, DEPTH_SHROUD, ESSENCE_SHIFT, HERO_DEF, POUNCE, SALTWATER_SHIV, SHADOW_DANCE, SLARK,
    SLARK_TALENTS,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        DARK_PACT,
        POUNCE,
        SALTWATER_SHIV,
        DEPTH_SHROUD,
        ESSENCE_SHIFT,
        SHADOW_DANCE,
    ],
    effects: &[
        buff(278, "modifier_slark_dark_pact"),
        buff(279, "modifier_slark_pounce"),
        debuff(280, "modifier_slark_pounce_leash"),
        EffectDef {
            stack: crate::StackPolicy::Multiple,
            ..dispellable_debuff(281, "modifier_slark_saltwater_shiv_effect")
        },
        EffectDef {
            stack: crate::StackPolicy::Multiple,
            ..buff(282, "modifier_slark_saltwater_shiv_buff")
        },
        EffectDef {
            stack: crate::StackPolicy::Multiple,
            ..buff(283, "modifier_slark_essence_shift_buff")
        },
        EffectDef {
            kept_through_death: true,
            stack: crate::StackPolicy::Multiple,
            ..debuff(284, "modifier_slark_essence_shift_debuff_counter")
        },
        gathered(285, "modifier_slark_essence_shift_permanent_buff"),
        buff(286, "modifier_slark_shadow_dance"),
        buff(287, "modifier_slark_shadow_dance_passive_regen"),
    ],
    data: &data::NPC_DOTA_HERO_SLARK,
    ability_data: data::ABILITY_ROWS,
};
