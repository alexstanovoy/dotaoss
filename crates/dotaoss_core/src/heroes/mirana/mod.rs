//! Mirana (`npc_dota_hero_mirana`) — Dota 7.42 hero definition.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/mirana_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, fleeting};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data};

include!(concat!(env!("OUT_DIR"), "/hero_mirana.rs"));
