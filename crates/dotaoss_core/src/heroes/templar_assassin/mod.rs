//! Templar Assassin (`npc_dota_hero_templar_assassin`) at Dota 7.42's numbers.

pub use dotaoss_data::heroes::templar_assassin as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, HitCount, UnitDef};

include!("definition.rs");
