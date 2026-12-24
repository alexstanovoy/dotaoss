//! Rubick (`npc_dota_hero_rubick`), Dota 7.42a.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/rubick_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, hidden};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, AbilityValue, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

/// Percent farther Telekinesis throws Rubick or an ally than it does an enemy (Aghanim's Shard).
pub const TELEKINESIS_FRIENDLY_THROW_PCT: &AbilityValue =
    data::RUBICK_TELEKINESIS.value("shard_max_land_distance_bonus_pct");

include!(concat!(env!("OUT_DIR"), "/hero_rubick.rs"));
