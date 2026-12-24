//! Troll Warlord (`npc_dota_hero_troll_warlord`) — Dota 7.42a hero definition.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/troll_warlord_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_troll_warlord.rs"));
