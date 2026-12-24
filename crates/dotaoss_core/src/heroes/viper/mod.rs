//! Viper (`npc_dota_hero_viper`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/viper_data.rs"));
}
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::{nethertoxin_dps, predator_damage, viper_strike_slow};
pub use kit::{
    CORROSIVE_SKIN, HERO_DEF, NETHERTOXIN, NOSE_DIVE, POISON_ATTACK, PREDATOR, VIPER, VIPER_STRIKE,
    VIPER_TALENTS,
};

use crate::EffectDef;
use crate::effect::{buff, debuff};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_viper.rs"));
