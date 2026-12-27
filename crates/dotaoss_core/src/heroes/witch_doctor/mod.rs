//! Witch Doctor (`npc_dota_hero_witch_doctor`) at Dota 7.42's numbers.

pub use dotaoss_data::heroes::witch_doctor as data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{death_ward_interval_third_ms, maledict_burst_damage, paralyzing_cask_damage};
pub use kit::{
    DEATH_WARD, GRIS_GRIS, HERO_DEF, MALEDICT, PARALYZING_CASK, VOODOO_RESTORATION,
    VOODOO_SWITCHEROO, WITCH_DOCTOR, WITCH_DOCTOR_TALENTS,
};

use crate::EffectDef;
use crate::effect::{buff, debuff};
use crate::heroes::HeroEntry;

include!("definition.rs");
