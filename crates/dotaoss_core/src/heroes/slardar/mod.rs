//! Slardar (`npc_dota_hero_slardar`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/slardar_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, Ms, UnitDef, ability_from_data,
    unit_from_hero_data,
};

/// How long Seaborn Sentinel outlasts the puddle that gave it, which its script does not say
/// (measured on build 7029).
pub const PUDDLE_LINGER: Ms = Ms::secs("0.5");

include!(concat!(env!("OUT_DIR"), "/hero_slardar.rs"));
