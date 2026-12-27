//! Bex & Bogg (`npc_dota_hero_bex`) — Dota 7.42a build 7029 hero definition.

pub use dotaoss_data::heroes::bex as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, dispellable_debuff, hidden, strong_debuff};
use crate::{
    AbilityDef, EffectDef, GoldRange, HeroDef, HeroEntry, State, StateRow, UnitDef,
    ability_from_data, rules, unit_from_hero_data,
};

include!("definition.rs");
