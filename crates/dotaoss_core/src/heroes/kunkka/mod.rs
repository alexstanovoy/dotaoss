//! Kunkka (`npc_dota_hero_kunkka`): Torrent, Tidebringer, X Marks the Spot / Return,
//! Admiral's Rum (innate), Tidal Wave (Aghanim's Shard), and Ghostship.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/kunkka_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_kunkka.rs"));

/// How far Tidal Wave catches the middle of a unit before, behind and to the sides of its front,
/// which is as wide as its `radius` (measured on build 7029).
pub const TIDAL_WAVE_DEPTH: i32 = 100;
