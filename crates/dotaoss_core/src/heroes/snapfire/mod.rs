//! Snapfire (`npc_dota_hero_snapfire`) at Dota 7.42's numbers.

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, EffectDef, HeroDef, TargetFilter, UnitDef, ability_from_data,
    ticks_of_ms, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_snapfire.rs"));
