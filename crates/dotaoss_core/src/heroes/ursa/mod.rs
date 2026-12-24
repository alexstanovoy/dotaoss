//! Ursa (`npc_dota_hero_ursa`) — Dota 7.42 hero definition.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/ursa_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_ursa.rs"));
