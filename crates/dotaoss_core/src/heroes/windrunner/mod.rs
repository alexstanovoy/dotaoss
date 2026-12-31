//! Windranger (`npc_dota_hero_windrunner`) — Dota 7.42 hero definition.

pub use dotaoss_data::heroes::windrunner as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, fleeting, strong_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
