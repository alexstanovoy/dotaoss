//! Lifestealer (`npc_dota_hero_life_stealer`) — Dota 7.42 hero definition.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/life_stealer_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, Period};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff, gathered};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_life_stealer.rs"));
