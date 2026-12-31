//! Warlock (`npc_dota_hero_warlock`), Dota 7.42.

pub use dotaoss_data::heroes::warlock as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
