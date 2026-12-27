//! Arc Warden (`npc_dota_hero_arc_warden`), Dota 7.42a.

pub use dotaoss_data::heroes::arc_warden as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, CastRange, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
