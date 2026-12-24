//! Sniper (`npc_dota_hero_sniper`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/sniper_data.rs"));
}
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::{headshot_knockback_distance, keen_scope_damage, keen_scope_per_100_milli};
pub use kit::{
    ASSASSINATE, CONCUSSIVE_GRENADE, HEADSHOT, HERO_DEF, KEEN_SCOPE, SHRAPNEL, SNIPER,
    SNIPER_TALENTS, TAKE_AIM,
};

use crate::EffectDef;
use crate::effect::{debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_sniper.rs"));
