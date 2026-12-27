//! Shadow Shaman (`npc_dota_hero_shadow_shaman`) at Dota 7.42's numbers.

pub use dotaoss_data::heroes::shadow_shaman as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, HitCount, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
