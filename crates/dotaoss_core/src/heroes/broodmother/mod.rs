//! Broodmother (`npc_dota_hero_broodmother`), Dota 7.42.

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, Aim, EffectId, Fixed, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef, ability_from_data, rules,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_broodmother.rs"));
