//! Keeper of the Light (`npc_dota_hero_keeper_of_the_light`), Dota 7.42.

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, HitCount, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_keeper_of_the_light.rs"));
