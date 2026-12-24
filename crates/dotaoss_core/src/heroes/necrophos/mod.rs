//! Necrophos (`npc_dota_hero_necrolyte`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/necrophos_data.rs"));
}
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::{
    heartstopper_scepter_dps_milli, heartstopper_tick_damage, reapers_scythe_damage,
    sadist_regen_milli,
};
pub use kit::{
    DEATH_PULSE, DEATH_SEEKER, GHOST_SHROUD, HEARTSTOPPER_AURA, HERO_DEF, NECROPHOS,
    NECROPHOS_TALENTS, REAPERS_SCYTHE, SADIST,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, gathered};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_necrophos.rs"));
