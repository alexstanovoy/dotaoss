//! Outworld Destroyer (`npc_dota_hero_obsidian_destroyer`) — Dota 7.42 hero definition.

pub use dotaoss_data::heroes::obsidian_destroyer as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, fleeting};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
