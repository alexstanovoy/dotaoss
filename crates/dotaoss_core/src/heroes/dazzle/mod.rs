//! Dazzle (`npc_dota_hero_dazzle`): Poison Touch, Shallow Grave, Shadow Wave,
//! Through the Realm (Aghanim's Shard), Weave (`dazzle_innate_weave` innate),
//! and Nothl Projection / End Projection.

pub use dotaoss_data::heroes::dazzle as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

include!("definition.rs");
