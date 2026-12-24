//! Faceless Void (`npc_dota_hero_faceless_void`) at Dota 7.42a's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/faceless_void_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef};

include!(concat!(env!("OUT_DIR"), "/hero_faceless_void.rs"));
