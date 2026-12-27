//! Gyrocopter (`npc_dota_hero_gyrocopter`) at Dota 7.42's numbers.

pub use dotaoss_data::heroes::gyrocopter as data;
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::{afterburner_duration_ticks, call_down_strike_pos};
pub use kit::{
    AFTERBURNER, CALL_DOWN, FLAK_CANNON, GYROCOPTER, GYROCOPTER_TALENTS, HERO_DEF, HOMING_MISSILE,
    HOMING_MISSILE_UNIT, ROCKET_BARRAGE, SIDE_GUNNER,
};

use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;

include!("definition.rs");
