//! Shadow Fiend: the razes, the souls, the presence and the requiem.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/shadow_fiend_data.rs"));
}
mod formulas;
mod kit;
pub(crate) mod numbers;
pub mod stats;

pub use formulas::*;
pub use kit::*;

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting, gathered};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_shadow_fiend.rs"));
