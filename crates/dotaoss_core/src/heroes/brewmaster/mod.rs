//! Brewmaster (`npc_dota_hero_brewmaster`), Dota 7.42a.

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, Dec as D, EffectDef, GoldRange, HeroDef, UnitDef, ability_from_data,
    per_tick_of, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_brewmaster.rs"));
