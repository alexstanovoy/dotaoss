//! Spirit Breaker (`npc_dota_hero_spirit_breaker`): Charge of Darkness, Bulldoze,
//! Greater Bash, Planar Pocket (Aghanim's Shard), Empowering Haste (`spirit_breaker_bull_rush`
//! innate), and Nether Strike.

pub use dotaoss_data::heroes::spirit_breaker as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, fleeting};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, TargetFilter, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
