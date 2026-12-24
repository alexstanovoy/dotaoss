//! Snapfire (`npc_dota_hero_snapfire`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/snapfire_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, EffectDef, HeroDef, TargetFilter, UnitDef, ability_from_data,
    ticks_of_ms, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_snapfire.rs"));

/// How far Scatterblast's talent knocks back a target it leaves no distance to, in world units: one
/// at the edge of `point_blank_range` not at all (measured on build 7029).
pub const SCATTERBLAST_KNOCKBACK: i32 = 200;
/// How long the glob a Firesnap Cookie leaves behind with Aghanim's Shard is in the air, in
/// milliseconds (measured on build 7029).
pub const COOKIE_GLOB_TRAVEL_MS: i32 = 250;
/// How many armor reductions of Lil' Shredder a unit wears at most: a bound, which none of its shots
/// come near.
pub const MAX_SHRED_STACKS: u16 = 20;
