//! Gyrocopter (`npc_dota_hero_gyrocopter`) at Dota 7.42's numbers.

pub(crate) mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{afterburner_duration_ticks, call_down_strike_pos};
pub use kit::{
    AFTERBURNER, CALL_DOWN, FLAK_CANNON, GYROCOPTER, GYROCOPTER_TALENTS, HERO_DEF, HOMING_MISSILE,
    HOMING_MISSILE_UNIT, ROCKET_BARRAGE, SIDE_GUNNER,
};

use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ROCKET_BARRAGE,
        HOMING_MISSILE,
        FLAK_CANNON,
        AFTERBURNER,
        SIDE_GUNNER,
        CALL_DOWN,
    ],
    effects: &[
        fleeting(288, "modifier_gyrocopter_rocket_barrage"),
        debuff(289, "modifier_gyrocopter_homing_missile"),
        buff(290, "modifier_gyrocopter_flak_cannon"),
        dispellable_debuff(291, "modifier_gyrocopter_call_down_slow"),
        fleeting(292, "modifier_gyrocopter_afterburner"),
    ],
    data: &data::NPC_DOTA_HERO_GYROCOPTER,
    ability_data: data::ABILITY_ROWS,
};
