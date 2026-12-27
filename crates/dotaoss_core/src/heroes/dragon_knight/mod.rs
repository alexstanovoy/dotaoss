//! Dragon Knight (`npc_dota_hero_dragon_knight`) at Dota 7.42's numbers.

pub use dotaoss_data::heroes::dragon_knight as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::ability::BlockTiming;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef};

include!("definition.rs");
