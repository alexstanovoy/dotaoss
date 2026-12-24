//! Clinkz (`npc_dota_hero_clinkz`) at Dota 7.42a's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/clinkz_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, Angle, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, fleeting};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::{AbilityDef, EffectDef, HeroDef, HitCount, UnitDef};

/// Where the ring of Skeleton Walk's archers opens: due south, whichever way Clinkz faces (Dota
/// 7.42a, build 7029).
pub const SKELETON_RING_START: Angle = Angle { brads: 49_152 };

/// How many of the ring's archers stand at `skeleton_offset`; the rest are `skeleton_offset_min`
/// away.
pub const SKELETON_OUTER_COUNT: u32 = 2;

include!(concat!(env!("OUT_DIR"), "/hero_clinkz.rs"));
