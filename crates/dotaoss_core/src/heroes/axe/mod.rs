//! Axe (`npc_dota_hero_axe`), Dota 7.42.

pub use dotaoss_data::heroes::axe as data;
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::{culling_blade_armor_bonus, faces_away, one_man_army_strength};
pub use kit::{
    AXE, AXE_TALENTS, BATTLE_HUNGER, BERSERKERS_CALL, COUNTER_HELIX, CULLING_BLADE, HERO_DEF,
    ONE_MAN_ARMY,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting, gathered};
use crate::heroes::HeroEntry;

include!("definition.rs");
