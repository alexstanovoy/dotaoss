//! Faceless Void (`npc_dota_hero_faceless_void`) at Dota 7.42a's numbers.

pub use dotaoss_data::heroes::faceless_void as data;
pub mod stats;

use dotaoss_data::AbilityData;
use dotaoss_data::heroes::companion_abilities::SPECIAL_BONUS_UNIQUE_FACELESS_VOID_4;
use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef};

include!("definition.rs");
