//! Brewmaster (`npc_dota_hero_brewmaster`), Dota 7.42a.

pub use dotaoss_data::heroes::brewmaster as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

include!("definition.rs");
