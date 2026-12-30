//! Nyx Assassin (`npc_dota_hero_nyx_assassin`) — Dota 7.42 hero definition.

pub use dotaoss_data::heroes::nyx_assassin as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
