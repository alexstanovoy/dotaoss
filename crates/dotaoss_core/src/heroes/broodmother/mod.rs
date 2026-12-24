//! Broodmother (`npc_dota_hero_broodmother`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/broodmother_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, Aim, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, TickSchedule, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_broodmother.rs"));
