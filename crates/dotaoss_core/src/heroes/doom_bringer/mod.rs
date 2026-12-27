//! Doom (`npc_dota_hero_doom_bringer`): Devour, Scorched Earth, Infernal Blade,
//! Doom, and Lvl? Pain (innate).

pub use dotaoss_data::heroes::doom_bringer as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, HeroEntry, Pierces, TargetFilter, UnitDef,
    ability_from_data, unit_from_hero_data,
};

include!("definition.rs");
