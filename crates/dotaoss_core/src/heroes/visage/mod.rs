//! Visage (`npc_dota_hero_visage`), Dota 7.42a.

pub use dotaoss_data::heroes::visage as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef,
    ability_from_data, unit_from_hero_data,
};

include!("definition.rs");
