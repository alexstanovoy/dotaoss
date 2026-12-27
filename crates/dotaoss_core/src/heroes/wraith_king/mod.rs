//! Wraith King (`npc_dota_hero_skeleton_king`) at Dota 7.42's numbers.

pub use dotaoss_data::heroes::wraith_king as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef,
    ability_from_data, unit_from_hero_data,
};

include!("definition.rs");
