//! Vengeful Spirit (`npc_dota_hero_vengefulspirit`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/vengefulspirit_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_vengefulspirit.rs"));
