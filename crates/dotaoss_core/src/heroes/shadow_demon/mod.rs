//! Shadow Demon (`npc_dota_hero_shadow_demon`): Disruption, Disseminate,
//! Shadow Poison (+ Release), Demonic Cleanse (Aghanim's Shard),
//! Demonic Purge, and Menace innate.

pub use dotaoss_data::heroes::shadow_demon as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

include!("definition.rs");
