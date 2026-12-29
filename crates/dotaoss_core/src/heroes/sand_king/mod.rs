//! Sand King (`npc_dota_hero_sand_king`): Burrowstrike, Sand Storm, Stinger,
//! Epicenter, and Caustic Finale (innate).

pub use dotaoss_data::heroes::sand_king as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, UnitDef, ability_from_data, unit_from_hero_data,
};

include!("definition.rs");

/// Ratio between cast Epicenter slow duration (`linger_duration`, 3.0 s) and the Aghanim's Shard
/// passive pulse slow duration (1.5 s).
pub use dotaoss_data::engine_constants::EPICENTER_SHARD_SLOW_DIVISOR;
