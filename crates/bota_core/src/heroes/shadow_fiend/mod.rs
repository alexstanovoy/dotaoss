//! Shadow Fiend: the razes, the souls, the presence and the requiem.

pub(crate) mod data;
mod formulas;
mod kit;
pub(crate) mod numbers;

pub use formulas::*;
pub use kit::*;

use crate::EffectDef;
use crate::effect::{buff, debuff, fleeting, gathered};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        RAZE_NEAR,
        RAZE_MID,
        RAZE_FAR,
        REQUIEM,
        NECROMASTERY,
        PRESENCE,
        FEAST_OF_SOULS,
    ],
    effects: &[
        gathered(11, "modifier_nevermore_necromastery"),
        debuff(12, "modifier_nevermore_presence"),
        debuff(15, "modifier_nevermore_shadowraze_debuff"),
        EffectDef {
            strong_dispellable: true,
            ..debuff(17, "modifier_nevermore_requiem_fear")
        },
        debuff(18, "modifier_nevermore_requiem_slow"),
        fleeting(19, "modifier_nevermore_frenzy"),
        buff(20, "modifier_nevermore_feast_of_souls_linger"),
    ],
    data: &data::NPC_DOTA_HERO_NEVERMORE,
    ability_data: data::ABILITY_ROWS,
};
