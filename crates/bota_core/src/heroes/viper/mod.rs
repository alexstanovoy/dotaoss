//! Viper (`npc_dota_hero_viper`) at Dota 7.42's numbers.

pub(crate) mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{nethertoxin_dps, predator_damage, viper_strike_slow};
pub use kit::{
    CORROSIVE_SKIN, HERO_DEF, NETHERTOXIN, NOSE_DIVE, POISON_ATTACK, PREDATOR, VIPER, VIPER_STRIKE,
    VIPER_TALENTS,
};

use crate::EffectDef;
use crate::effect::{buff, debuff};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        POISON_ATTACK,
        NETHERTOXIN,
        CORROSIVE_SKIN,
        NOSE_DIVE,
        PREDATOR,
        VIPER_STRIKE,
    ],
    effects: &[
        EffectDef {
            dispellable: true,
            ..debuff(261, "modifier_viper_poison_attack_slow")
        },
        debuff(262, "modifier_viper_nethertoxin"),
        EffectDef {
            dispellable: true,
            ..debuff(263, "modifier_viper_corrosive_skin_slow")
        },
        debuff(264, "modifier_viper_viper_strike_slow"),
        buff(265, "modifier_viper_nose_dive"),
    ],
    data: &data::NPC_DOTA_HERO_VIPER,
    ability_data: data::ABILITY_ROWS,
};
