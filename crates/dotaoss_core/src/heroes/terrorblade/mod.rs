//! Terrorblade (`npc_dota_hero_terrorblade`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/terrorblade_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::bounded_pool::{Supply, pool_room};
use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_terrorblade.rs"));
