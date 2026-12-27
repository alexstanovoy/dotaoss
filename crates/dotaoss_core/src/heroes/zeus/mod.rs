//! Zeus (`npc_dota_hero_zuus`) at Dota 7.42's numbers.

pub use dotaoss_data::heroes::zeus as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, HitCount, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
