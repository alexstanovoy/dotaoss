//! Shadow Fiend: the razes, the souls, the presence and the requiem.

pub use dotaoss_data::heroes::shadow_fiend as data;
mod formulas;
mod kit;
pub(crate) mod numbers;
pub mod stats;

pub use formulas::*;
pub use kit::*;

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting, gathered};
use crate::heroes::HeroEntry;

include!("definition.rs");
