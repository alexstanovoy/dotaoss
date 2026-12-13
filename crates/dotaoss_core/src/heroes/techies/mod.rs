//! Techies (`npc_dota_hero_techies`) at Dota 7.42's numbers.

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, Aim, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, EffectDef, GoldRange, HeroDef, HitCount, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_techies.rs"));
