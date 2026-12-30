//! Ringmaster (`npc_dota_hero_ringmaster`) — Dota 7.42 hero definition.

pub use dotaoss_data::heroes::ringmaster as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting, gathered};
use crate::{
    AbilityDef, EffectDef, HeroDef, HeroEntry, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

/// Which way each Spotlight beam first leaves the centre of its zone, in brads from due east. They
/// sweep a rose of as many petals, and these are the headings on which it goes through its centre.
pub const SPOTLIGHT_HEADINGS: [u16; 3] = [60_075, 16_384, 38_229];

/// Distance from Wheel of Wonder's centre where mesmerized victims stop walking.
pub const WHEEL_STOP_DISTANCE: i32 = dotaoss_data::measured::RINGMASTER_WHEEL_STOP_DISTANCE;

include!("definition.rs");
