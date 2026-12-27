//! Lifestealer (`npc_dota_hero_life_stealer`) — Dota 7.42 hero definition.

pub use dotaoss_data::heroes::life_stealer as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, Period};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff, gathered};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

include!("definition.rs");
