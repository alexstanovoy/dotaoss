//! Magnus (`npc_dota_hero_magnataur`) — Dota 7.42 hero definition.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/magnataur_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{debuff, dispellable_debuff, fleeting, strong_debuff};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_magnataur.rs"));
