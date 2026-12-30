//! Earthshaker (`npc_dota_hero_earthshaker`), Dota 7.42.

pub use dotaoss_data::heroes::earthshaker as data;
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::slugger_body_damage;
pub use kit::{
    AFTERSHOCK, EARTHSHAKER, EARTHSHAKER_TALENTS, ECHO_SLAM, ENCHANT_TOTEM, FISSURE, HERO_DEF,
    SLUGGER,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, fleeting};
use crate::heroes::HeroEntry;

include!("definition.rs");
