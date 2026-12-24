//! Lycan (`npc_dota_hero_lycan`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/lycan_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff, hidden};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data};

include!(concat!(env!("OUT_DIR"), "/hero_lycan.rs"));
