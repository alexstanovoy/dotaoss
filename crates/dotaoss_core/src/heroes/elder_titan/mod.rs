//! Elder Titan (`npc_dota_hero_elder_titan`), Dota 7.42.

pub use dotaoss_data::heroes::elder_titan as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, Ms, UnitDef, ability_from_data, unit_from_hero_data};

include!("definition.rs");
