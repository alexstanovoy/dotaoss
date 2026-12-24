//! Meepo (`npc_dota_hero_meepo`), Dota 7.42a.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/meepo_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data};

include!(concat!(env!("OUT_DIR"), "/hero_meepo.rs"));
