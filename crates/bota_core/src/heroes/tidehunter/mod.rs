//! Tidehunter (`npc_dota_hero_tidehunter`), Dota 7.42.

pub(crate) mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{anchor_smash_radius, kraken_shell_block, leviathans_catch_bonuses};
pub use kit::{
    ANCHOR_SMASH, DEAD_IN_THE_WATER, DEAD_IN_THE_WATER_ANCHOR, GUSH, HERO_DEF, KRAKEN_SHELL,
    LEVIATHANS_CATCH, LEVIATHANS_CATCH_FISH, RAVAGE, TIDEHUNTER, TIDEHUNTER_TALENTS,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        GUSH,
        KRAKEN_SHELL,
        ANCHOR_SMASH,
        DEAD_IN_THE_WATER,
        RAVAGE,
        LEVIATHANS_CATCH,
    ],
    effects: &[
        dispellable_debuff(254, "modifier_tidehunter_gush"),
        EffectDef {
            kept_through_death: true,
            ..buff(255, "modifier_tidehunter_kraken_shell")
        },
        buff(256, "modifier_tidehunter_kraken_shell_boost"),
        dispellable_debuff(257, "modifier_tidehunter_anchor_smash"),
        EffectDef {
            strong_dispellable: true,
            ..debuff(258, "modifier_tidehunter_ravage")
        },
        debuff(259, "modifier_tidehunter_dead_in_the_water"),
        gathered(260, "modifier_tidehunter_leviathans_catch"),
    ],
    data: &data::NPC_DOTA_HERO_TIDEHUNTER,
    ability_data: data::ABILITY_ROWS,
};
