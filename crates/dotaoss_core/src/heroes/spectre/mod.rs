//! Spectre (`npc_dota_hero_spectre`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/spectre_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_spectre.rs"));

/// How far from Spectre, towards its target, a Shadow Step illusion sets out (measured on build
/// 7029).
pub const SHADOW_STEP_START: i32 = 50;
