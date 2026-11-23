//! Axe (`npc_dota_hero_axe`), Dota 7.42.

pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{culling_blade_armor_bonus, one_man_army_strength};
pub use kit::{
    AXE, AXE_TALENTS, BATTLE_HUNGER, BERSERKERS_CALL, COUNTER_HELIX, CULLING_BLADE, HERO_DEF,
    ONE_MAN_ARMY,
};
