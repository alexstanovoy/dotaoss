//! Ringmaster (`npc_dota_hero_ringmaster`) — Dota 7.42 hero definition.

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting, gathered};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_ringmaster.rs"));
