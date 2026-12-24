//! Bane (`npc_dota_hero_bane`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/bane_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{debuff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_bane.rs"));
