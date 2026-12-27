//! Jakiro (`npc_dota_hero_jakiro`) at Dota 7.42's numbers.

pub use dotaoss_data::heroes::jakiro as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, EffectDef, HeroDef, Pierces, TickSchedule, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
