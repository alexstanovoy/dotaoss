//! Juggernaut (`npc_dota_hero_juggernaut`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/juggernaut_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::buff;
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, HitCount, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_juggernaut.rs"));
