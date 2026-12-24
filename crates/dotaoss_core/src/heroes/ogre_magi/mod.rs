//! Ogre Magi (`npc_dota_hero_ogre_magi`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/ogre_magi_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_ogre_magi.rs"));
