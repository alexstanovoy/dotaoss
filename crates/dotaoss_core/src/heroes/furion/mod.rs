//! Nature's Prophet (`npc_dota_hero_furion`) at Dota 7.42a's numbers.

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::unit::BARE_UNIT;
use crate::{AbilityDef, EffectDef, GoldRange, HeroDef, UnitDef};

include!(concat!(env!("OUT_DIR"), "/hero_furion.rs"));
