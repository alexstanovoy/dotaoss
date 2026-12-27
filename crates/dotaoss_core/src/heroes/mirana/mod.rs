//! Mirana (`npc_dota_hero_mirana`) — Dota 7.42 hero definition.

pub use dotaoss_data::heroes::mirana as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, fleeting};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data};

include!("definition.rs");
