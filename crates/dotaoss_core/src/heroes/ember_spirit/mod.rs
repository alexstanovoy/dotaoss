//! Ember Spirit (`npc_dota_hero_ember_spirit`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/ember_spirit_data.rs"));
}

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data};

include!(concat!(env!("OUT_DIR"), "/hero_ember_spirit.rs"));
