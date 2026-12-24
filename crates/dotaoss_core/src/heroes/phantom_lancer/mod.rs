//! Phantom Lancer (`npc_dota_hero_phantom_lancer`), Dota 7.42a.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/phantom_lancer_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, Aim, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_phantom_lancer.rs"));
