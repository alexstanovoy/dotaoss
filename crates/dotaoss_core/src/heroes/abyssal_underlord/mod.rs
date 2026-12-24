//! Underlord (`npc_dota_hero_abyssal_underlord`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/abyssal_underlord_data.rs"));
}
pub mod numbers;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::ability::TargetFilter;
use crate::effect::{debuff, dispellable_debuff, fleeting, gathered};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef};

include!(concat!(env!("OUT_DIR"), "/hero_abyssal_underlord.rs"));
