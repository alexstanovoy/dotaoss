//! Puck (`npc_dota_hero_puck`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/puck_data.rs"));
}

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef};

include!(concat!(env!("OUT_DIR"), "/hero_puck.rs"));
