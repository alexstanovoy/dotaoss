//! Dark Seer (`npc_dota_hero_dark_seer`) — Dota 7.42 hero definition.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/dark_seer_data.rs"));
}
pub mod stats;

use std::num::NonZeroU32;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

/// How far a unit surged with the Shard travels between two puddles of its trail (Dota 7.42a,
/// build 7029).
pub const SURGE_TRAIL_STEP: i32 = 110;

/// How long the trail stays on a unit that has left it.
pub const SURGE_TRAIL_LINGER: NonZeroU32 =
    NonZeroU32::new(crate::rules::TICKS_PER_SECOND).expect("a second is not empty");

include!(concat!(env!("OUT_DIR"), "/hero_dark_seer.rs"));
