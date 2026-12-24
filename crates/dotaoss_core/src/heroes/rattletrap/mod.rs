//! Clockwerk (`npc_dota_hero_rattletrap`) at Dota 7.42a's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/rattletrap_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting, gathered};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, HitCount, UnitDef};

include!(concat!(env!("OUT_DIR"), "/hero_rattletrap.rs"));
