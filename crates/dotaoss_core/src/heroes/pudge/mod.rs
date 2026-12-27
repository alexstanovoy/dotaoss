//! Pudge: the hook, the rot, the meat shield, the flesh heap and the
//! dismember.

pub use dotaoss_data::heroes::pudge as data;
mod formulas;
mod kit;
pub(crate) mod numbers;
pub mod stats;

pub use formulas::*;
pub use kit::*;

use crate::EffectDef;
use crate::effect::{buff, debuff, gathered, hidden};
use crate::heroes::HeroEntry;

include!("definition.rs");
