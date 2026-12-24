//! Night Stalker (`npc_dota_hero_night_stalker`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/night_stalker_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, Aim, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_night_stalker.rs"));
