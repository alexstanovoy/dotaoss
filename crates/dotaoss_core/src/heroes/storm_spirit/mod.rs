//! Storm Spirit (`npc_dota_hero_storm_spirit`): Static Remnant, Electric Vortex,
//! Overload, Ball Lightning, and Galvanized (innate).

pub use dotaoss_data::heroes::storm_spirit as data;
pub mod stats;

use dotaoss_proto::{AbilityId, Aim, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, fleeting, gathered};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
