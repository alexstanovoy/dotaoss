//! Razor (`npc_dota_hero_razor`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/razor_data.rs"));
}
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{
    plasma_field_damage, plasma_field_radius_at, plasma_field_slow_pct, unstable_current_move_pct,
};
pub use kit::{
    EYE_OF_THE_STORM, HERO_DEF, PLASMA_FIELD, RAZOR, RAZOR_TALENTS, STATIC_LINK, STORM_SURGE,
    UNSTABLE_CURRENT,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_razor.rs"));
