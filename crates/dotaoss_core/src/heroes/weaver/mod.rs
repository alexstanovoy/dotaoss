//! Weaver (`npc_dota_hero_weaver`): The Swarm, Shukuchi, Geminate Attack,
//! Time Lapse (+ Scepter Ally Time Lapse), and Threads of Fate innate.

pub use dotaoss_data::heroes::weaver as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, HitCount, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
