//! Dawnbreaker (`npc_dota_hero_dawnbreaker`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/dawnbreaker_data.rs"));
}
pub mod stats;

use std::num::NonZeroU32;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

/// How long Celestial Hammer's fire goes on burning a unit that has left its trail (Dota 7.42a,
/// build 7029).
pub const FLARE_LINGER: NonZeroU32 =
    NonZeroU32::new(crate::rules::TICKS_PER_SECOND).expect("a second is not empty");

include!(concat!(env!("OUT_DIR"), "/hero_dawnbreaker.rs"));
