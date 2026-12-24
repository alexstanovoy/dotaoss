//! Chen (`npc_dota_hero_chen`), Dota 7.42a.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/chen_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

/// How long a buff Chen renews on every tick lasts: enough not to lapse between two of them.
pub const RENEWED_BUFF_TICKS: u32 = 2;

include!(concat!(env!("OUT_DIR"), "/hero_chen.rs"));
