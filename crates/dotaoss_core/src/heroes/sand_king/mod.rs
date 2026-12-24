//! Sand King (`npc_dota_hero_sand_king`): Burrowstrike, Sand Storm, Stinger,
//! Epicenter, and Caustic Finale (innate).

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/sand_king_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_sand_king.rs"));
