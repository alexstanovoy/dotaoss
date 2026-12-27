//! Monkey King (`npc_dota_hero_monkey_king`) — Dota 7.42 hero definition.

pub use dotaoss_data::heroes::monkey_king as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data, unit_from_hero_data,
};

include!("definition.rs");
