//! Pugna (`npc_dota_hero_pugna`) — Dota 7.42 hero definition.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/pugna_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, HitCount, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_pugna.rs"));
