//! Chen (`npc_dota_hero_chen`), Dota 7.42a.

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, TargetFilter, UnitDef,
    ability_from_data, per_tick_of, rules, turn_rate_brads, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_chen.rs"));
