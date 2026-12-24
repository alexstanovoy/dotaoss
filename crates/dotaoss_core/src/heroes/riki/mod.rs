//! Riki: his numbers, his body, his abilities, his talents and his formulas.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/riki_data.rs"));
}
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::{
    backstab_bonus_potency_bp, backstab_damage, backstab_multiplier_milli,
    tricks_of_the_trade_damage,
};
pub use kit::{
    BLINK_STRIKE, CLOAK_AND_DAGGER, HERO_DEF, RIKI, RIKI_INNATE_BACKSTAB_DEF, RIKI_TALENTS,
    SMOKE_SCREEN, TRICKS_OF_THE_TRADE,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff, hidden};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_riki.rs"));
