//! Primal Beast (`npc_dota_hero_primal_beast`) at Dota 7.42's numbers.

pub use dotaoss_data::heroes::primal_beast as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

/// Headings of a Rock Throw's three fragments, in brads from the way the rock flew: straight on,
/// and 25 degrees to either side.
pub const ROCK_FRAGMENT_HEADINGS: [u16; 3] = [0, 4_551, 60_985];

include!("definition.rs");
