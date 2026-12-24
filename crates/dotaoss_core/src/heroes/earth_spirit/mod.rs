//! Earth Spirit (`npc_dota_hero_earth_spirit`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/earth_spirit_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, Aim, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_earth_spirit.rs"));
