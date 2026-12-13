//! Hoodwink (`npc_dota_hero_hoodwink`): Acorn Shot, Bushwhack, Scurry, Decoy (Aghanim's Scepter),
//! Hunter's Boomerang (Aghanim's Shard), Sharpshooter / Release, and Mistwoods Wayfarer (innate).

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, Aim, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_hoodwink.rs"));
