//! Ancient Apparition (`npc_dota_hero_ancient_apparition`) — Dota 7.42 hero definition.

pub use dotaoss_data::heroes::ancient_apparition as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{debuff, dispellable_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
