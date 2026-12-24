//! Keeper of the Light (`npc_dota_hero_keeper_of_the_light`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/keeper_of_the_light_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, HitCount, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_keeper_of_the_light.rs"));

/// How much of its channel an Illuminate has behind it as it begins, for what it has gathered when
/// it is let go early (measured on build 7029).
pub const ILLUMINATE_HEAD_START: crate::Ms = crate::Ms::secs("0.3");
