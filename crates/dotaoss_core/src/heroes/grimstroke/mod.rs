//! Grimstroke (`npc_dota_hero_grimstroke`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/grimstroke_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::ability::BlockTiming;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, HitCount, UnitDef};

include!(concat!(env!("OUT_DIR"), "/hero_grimstroke.rs"));

/// How far from Grimstroke, towards its target, a phantom sets out (measured on build 7029).
pub const PHANTOM_START: i32 = 150;
/// How far short of `chain_latch_radius` a soulbound unit comes to a stop as he walks away from
/// his partner (measured on build 7029).
pub const SOULBIND_SLACK: i32 = 5;
/// World units a second a soulbound unit may walk away for each unit of chain he has left
/// (measured on build 7029).
pub const SOULBIND_PACE: i32 = 4;
