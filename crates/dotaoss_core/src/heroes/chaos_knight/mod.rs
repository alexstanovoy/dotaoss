//! Chaos Knight (`npc_dota_hero_chaos_knight`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/chaos_knight_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_chaos_knight.rs"));

/// World units beyond Chaos Knight where Reality Rift sets its target down (Dota 7.42a, build
/// 7029); its script does not say.
pub const REALITY_RIFT_SPACING: i32 = 62;
