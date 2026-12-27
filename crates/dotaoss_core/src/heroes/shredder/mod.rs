//! Timbersaw (`npc_dota_hero_shredder`): Whirling Death, Timber Chain, Reactive Armor,
//! Flamethrower (Aghanim's Shard), Chakram / Return Chakram, and Exposure Therapy (innate).

pub use dotaoss_data::heroes::shredder as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data, unit_from_hero_data,
};

include!("definition.rs");

/// How far short of the tree it holds Timber Chain sets Timbersaw down, in world units (measured
/// on build 7029).
pub const TIMBER_CHAIN_STANDOFF: i32 = 112;
/// How often the barrier of Reactive Armor grows, in milliseconds (measured on build 7029).
pub const BARRIER_GROWTH_INTERVAL_MS: i32 = 100;
