//! Io (`npc_dota_hero_wisp`), Dota 7.42.

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, Angle, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, EffectDef, HeroDef, TargetFilter, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_wisp.rs"));
