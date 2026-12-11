//! Marci (`npc_dota_hero_marci`) at Dota 7.42's numbers.

pub mod data;
pub mod stats;

use bota_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::ability::{BlockTiming, TargetFilter};
use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef};

include!(concat!(env!("OUT_DIR"), "/hero_marci.rs"));
