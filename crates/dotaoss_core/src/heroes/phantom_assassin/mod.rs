//! Phantom Assassin (`npc_dota_hero_phantom_assassin`), Dota 7.42.

pub mod data;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, Pierces, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};
use data::NPC_DOTA_HERO_PHANTOM_ASSASSIN as DATA;

include!(concat!(env!("OUT_DIR"), "/hero_phantom_assassin.rs"));
