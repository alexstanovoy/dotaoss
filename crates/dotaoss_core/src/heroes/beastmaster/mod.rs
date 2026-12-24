//! Beastmaster (`npc_dota_hero_beastmaster`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/beastmaster_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

/// `beastmaster_hawk_dive`, the raptor's own ability: what its dive's damage is told as.
pub const HAWK_DIVE: AbilityId = AbilityId(914);

include!(concat!(env!("OUT_DIR"), "/hero_beastmaster.rs"));
