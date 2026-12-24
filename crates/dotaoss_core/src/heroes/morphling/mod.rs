//! Morphling (`npc_dota_hero_morphling`), Dota 7.42a.
//!
//! Morph lays a target hero's basic abilities over Morphling's own, at their ranks, while
//! Morphling keeps its body: attributes, pools, inventory and purse. Attribute Shift trades
//! Strength and Agility point by point.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/morphling_data.rs"));
}

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::buff;
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, CastRange, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_morphling.rs"));
