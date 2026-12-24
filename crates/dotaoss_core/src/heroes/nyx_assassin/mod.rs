//! Nyx Assassin (`npc_dota_hero_nyx_assassin`) — Dota 7.42 hero definition.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/nyx_assassin_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_nyx_assassin.rs"));
