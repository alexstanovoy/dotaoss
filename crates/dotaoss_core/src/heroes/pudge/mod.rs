//! Pudge: the hook, the rot, the meat shield, the flesh heap and the
//! dismember.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/pudge_data.rs"));
}
mod formulas;
mod kit;
pub(crate) mod numbers;
pub mod stats;

pub use formulas::*;
pub use kit::*;

use crate::EffectDef;
use crate::effect::{buff, debuff, gathered, hidden};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_pudge.rs"));
