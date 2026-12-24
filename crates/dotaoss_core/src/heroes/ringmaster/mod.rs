//! Ringmaster (`npc_dota_hero_ringmaster`) — Dota 7.42 hero definition.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/ringmaster_data.rs"));
}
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

include!(concat!(env!("OUT_DIR"), "/hero_ringmaster.rs"));
