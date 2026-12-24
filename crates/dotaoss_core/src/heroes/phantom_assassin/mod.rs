//! Phantom Assassin (`npc_dota_hero_phantom_assassin`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/phantom_assassin_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, Pierces, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};
use data::NPC_DOTA_HERO_PHANTOM_ASSASSIN as DATA;

/// What Phantom Strike leaves between her body and her target's (Dota 7.42a, build 7029).
pub const PHANTOM_STRIKE_GAP: i32 = 2;

include!(concat!(env!("OUT_DIR"), "/hero_phantom_assassin.rs"));
