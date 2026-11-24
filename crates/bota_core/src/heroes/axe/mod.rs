//! Axe (`npc_dota_hero_axe`), Dota 7.42.

pub(crate) mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{culling_blade_armor_bonus, one_man_army_strength};
pub use kit::{
    AXE, AXE_TALENTS, BATTLE_HUNGER, BERSERKERS_CALL, COUNTER_HELIX, CULLING_BLADE, HERO_DEF,
    ONE_MAN_ARMY,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting, gathered};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        BERSERKERS_CALL,
        BATTLE_HUNGER,
        COUNTER_HELIX,
        CULLING_BLADE,
        ONE_MAN_ARMY,
    ],
    effects: &[
        debuff(157, "modifier_axe_berserkers_call"),
        buff(158, "modifier_axe_berserkers_call_armor"),
        dispellable_debuff(159, "modifier_axe_battle_hunger"),
        EffectDef {
            kept_through_death: true,
            ..buff(160, "modifier_axe_battle_hunger_self_movespeed")
        },
        EffectDef {
            kept_through_death: true,
            ..buff(161, "modifier_axe_counter_helix")
        },
        dispellable_debuff(162, "modifier_axe_counter_helix_damage_reduction"),
        fleeting(163, "modifier_axe_culling_blade_boost"),
        gathered(164, "modifier_axe_culling_blade_permanent"),
        buff(165, "modifier_axe_one_man_army"),
    ],
    data: &data::NPC_DOTA_HERO_AXE,
    ability_data: data::ABILITY_ROWS,
};
