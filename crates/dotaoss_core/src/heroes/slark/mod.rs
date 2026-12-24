//! Slark (`npc_dota_hero_slark`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/slark_data.rs"));
}
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::{dark_pact_pulse_damage, essence_shift_duration_ticks, pounce_step_per_tick};
pub use kit::{
    DARK_PACT, DEPTH_SHROUD, ESSENCE_SHIFT, HERO_DEF, POUNCE, SALTWATER_SHIV, SHADOW_DANCE, SLARK,
    SLARK_TALENTS,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_slark.rs"));
