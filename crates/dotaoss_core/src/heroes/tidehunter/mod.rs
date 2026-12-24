//! Tidehunter (`npc_dota_hero_tidehunter`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/tidehunter_data.rs"));
}
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::{anchor_smash_radius, kraken_shell_block, leviathans_catch_bonuses};
pub use kit::{
    ANCHOR_SMASH, DEAD_IN_THE_WATER, DEAD_IN_THE_WATER_ANCHOR, GUSH, HERO_DEF, KRAKEN_SHELL,
    LEVIATHANS_CATCH, LEVIATHANS_CATCH_FISH, RAVAGE, TIDEHUNTER, TIDEHUNTER_TALENTS,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_tidehunter.rs"));
