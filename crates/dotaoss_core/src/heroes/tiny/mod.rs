//! Tiny (`npc_dota_hero_tiny`): Avalanche, Toss, Tree Grab / Tree Throw,
//! Tree Volley (Aghanim's Scepter), Grow, and Insurmountable (innate).

pub use dotaoss_data::heroes::tiny as data;
pub mod stats;

use dotaoss_proto::{AbilityId, Aim, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");
