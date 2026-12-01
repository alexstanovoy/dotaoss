//! Queen of Pain: her numbers, her body, her abilities, her talents and her formulas.

pub mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{shadow_strike_slow_pct, sonic_wave_tick_damage, succubus_lifesteal_bp};
pub use kit::{
    HERO_DEF, QOP_BLINK, QUEEN_OF_PAIN, QUEEN_OF_PAIN_TALENTS, SCREAM_OF_PAIN, SHADOW_STRIKE,
    SONIC_WAVE, SUCCUBUS,
};

use crate::EffectDef;
use crate::effect::{debuff, dispellable_debuff, hidden};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        SHADOW_STRIKE,
        QOP_BLINK,
        SCREAM_OF_PAIN,
        SONIC_WAVE,
        SUCCUBUS,
    ],
    effects: &[
        dispellable_debuff(153, "modifier_queenofpain_shadow_strike"),
        EffectDef {
            dispellable: false,
            stack: crate::StackPolicy::Multiple,
            ..debuff(154, "modifier_queenofpain_sonic_wave_damage")
        },
        EffectDef {
            dispellable: false,
            ..debuff(155, "modifier_queenofpain_sonic_wave_knockback")
        },
        EffectDef {
            kept_through_death: true,
            ..hidden(156, "modifier_queenofpain_succubus")
        },
    ],
    data: &data::NPC_DOTA_HERO_QUEENOFPAIN,
    ability_data: data::ABILITY_ROWS,
};
