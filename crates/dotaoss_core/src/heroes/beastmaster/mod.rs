//! Beastmaster (`npc_dota_hero_beastmaster`), Dota 7.42.

pub use dotaoss_data::heroes::beastmaster as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

/// `beastmaster_thunderhide_drum`, the Ancient Thunderhide's passive aura ability.
pub const THUNDERHIDE_DRUM: AbilityId = AbilityId(913);

/// `beastmaster_hawk_dive`, the raptor's own ability: what its dive's damage is told as.
pub const HAWK_DIVE: AbilityId = AbilityId(914);

include!("definition.rs");
