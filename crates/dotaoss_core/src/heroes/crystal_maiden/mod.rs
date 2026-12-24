//! Crystal Maiden (`npc_dota_hero_crystal_maiden`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/crystal_maiden_data.rs"));
}
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::{
    brilliance_aura_regen_hundredths, freezing_field_explosions_due,
    freezing_field_total_explosions, frostbite_beats_due, frostbite_tick_damage,
    glacial_guard_barrier_amount, glacial_guard_barrier_pct,
};
pub use kit::{
    BRILLIANCE_AURA, CRYSTAL_CLONE, CRYSTAL_CLONE_UNIT, CRYSTAL_MAIDEN, CRYSTAL_MAIDEN_TALENTS,
    CRYSTAL_NOVA, FREEZING_FIELD, FREEZING_FIELD_STOP, FROSTBITE, GLACIAL_GUARD, HERO_DEF,
};

use crate::EffectDef;
use crate::effect::{buff, debuff};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_crystal_maiden.rs"));
