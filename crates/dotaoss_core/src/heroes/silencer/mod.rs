//! Silencer (`npc_dota_hero_silencer`): Arcane Curse, Glaives of Wisdom, Last Word,
//! Brain Drain (innate), and Global Silence.

pub use dotaoss_data::heroes::silencer as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, gathered};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
