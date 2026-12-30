//! Bloodseeker (`npc_dota_hero_bloodseeker`) at Dota 7.42's numbers.

pub use dotaoss_data::heroes::bloodseeker as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

/// Measured Bloodrage HP-removal beat interval in milliseconds (`0.75` s).
pub const BLOODRAGE_DRAIN_INTERVAL_MS: u32 = dotaoss_data::measured::BLOODRAGE_DRAIN_INTERVAL_MS;

include!("definition.rs");
