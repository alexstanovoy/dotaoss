//! Skywrath Mage (`npc_dota_hero_skywrath_mage`) — Dota 7.42 hero definition.

pub use dotaoss_data::heroes::skywrath_mage as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff, fleeting};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
