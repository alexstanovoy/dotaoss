//! Lich (`npc_dota_hero_lich`) at Dota 7.42's numbers.

pub use dotaoss_data::heroes::lich as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, Period, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, HitCount, QUARTERS_A_PIP,
    TargetFilter, UnitDef, ability_from_data, unit_from_hero_data,
};

include!("definition.rs");
