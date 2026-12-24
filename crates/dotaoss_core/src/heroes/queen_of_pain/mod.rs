//! Queen of Pain: her numbers, her body, her abilities, her talents and her formulas.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/queen_of_pain_data.rs"));
}
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::{
    shadow_strike_slow_bp, shadow_strike_slow_pct, sonic_wave_tick_damage, succubus_lifesteal_bp,
};
pub use kit::{
    HERO_DEF, QOP_BLINK, QUEEN_OF_PAIN, QUEEN_OF_PAIN_TALENTS, SCREAM_OF_PAIN, SHADOW_STRIKE,
    SONIC_WAVE, SUCCUBUS,
};

use crate::EffectDef;
use crate::effect::{debuff, dispellable_debuff, hidden};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_queen_of_pain.rs"));
