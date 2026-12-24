//! Weaver (`npc_dota_hero_weaver`): The Swarm, Shukuchi, Geminate Attack,
//! Time Lapse (+ Scepter Ally Time Lapse), and Threads of Fate innate.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/weaver_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, HitCount, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_weaver.rs"));
