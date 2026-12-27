//! Night Stalker (`npc_dota_hero_night_stalker`), Dota 7.42.

pub use dotaoss_data::heroes::night_stalker as data;
pub mod stats;

use dotaoss_proto::{AbilityId, Aim, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

include!("definition.rs");
