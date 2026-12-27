//! Void Spirit (`npc_dota_hero_void_spirit`) at Dota 7.42's numbers.

pub use dotaoss_data::heroes::void_spirit as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data};

include!("definition.rs");
