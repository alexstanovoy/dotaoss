//! Undying (`npc_dota_hero_undying`) at Dota 7.42's numbers.

pub mod data;
pub mod stats;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::ability::{BlockTiming, TargetFilter};
use crate::effect::{buff, debuff, dispellable_debuff, strong_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::unit::BARE_UNIT;
use crate::{AbilityDef, EffectDef, GoldRange, HeroDef, HitCount, UnitDef};

include!(concat!(env!("OUT_DIR"), "/hero_undying.rs"));
