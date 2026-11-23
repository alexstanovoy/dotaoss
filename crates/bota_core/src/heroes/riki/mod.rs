//! Riki: his numbers, his body, his abilities, his talents and his formulas.

pub(crate) mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{
    backstab_bonus_potency_bp, backstab_damage, backstab_multiplier_milli,
    tricks_of_the_trade_damage,
};
pub use kit::{
    BLINK_STRIKE, CLOAK_AND_DAGGER, HERO_DEF, RIKI, RIKI_INNATE_BACKSTAB_DEF, RIKI_TALENTS,
    SMOKE_SCREEN, TRICKS_OF_THE_TRADE,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff, hidden};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        SMOKE_SCREEN,
        BLINK_STRIKE,
        TRICKS_OF_THE_TRADE,
        RIKI_INNATE_BACKSTAB_DEF,
        CLOAK_AND_DAGGER,
    ],
    effects: &[
        EffectDef {
            dispellable: false,
            ..debuff(272, "modifier_riki_smoke_screen")
        },
        dispellable_debuff(273, "modifier_riki_blinkstrike_slow"),
        EffectDef {
            dispellable: false,
            ..buff(274, "modifier_riki_tricks_of_the_trade_phase")
        },
        EffectDef {
            dispellable: false,
            ..buff(275, "modifier_riki_tricks_of_the_trade_ally")
        },
        EffectDef {
            dispellable: false,
            kept_through_death: true,
            ..buff(276, "modifier_riki_backstab")
        },
        EffectDef {
            kept_through_death: true,
            ..hidden(277, "modifier_riki_innate_backstab")
        },
    ],
    data: &data::NPC_DOTA_HERO_RIKI,
    ability_data: data::ABILITY_ROWS,
};
