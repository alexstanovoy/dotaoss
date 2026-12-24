//! Visage (`npc_dota_hero_visage`), Dota 7.42a.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/visage_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, AbilityValue as V, Behavior as B, BlockTiming, Dec as D, EffectDef,
    GoldRange, HeroDef, Lv, Ms, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_visage.rs"));
