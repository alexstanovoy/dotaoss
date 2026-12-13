//! Timbersaw (`npc_dota_hero_shredder`): Whirling Death, Timber Chain, Reactive Armor,
//! Flamethrower (Aghanim's Shard), Chakram / Return Chakram, and Exposure Therapy (innate).

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_shredder.rs"));
