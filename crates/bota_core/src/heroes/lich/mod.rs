//! Lich (`npc_dota_hero_lich`) at Dota 7.42's numbers.

pub mod data;
pub mod stats;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, HitCount, OBSERVER_WARD,
    QUARTERS_A_PIP, TargetFilter, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_lich.rs"));
