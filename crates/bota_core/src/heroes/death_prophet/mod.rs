//! Death Prophet (`npc_dota_hero_death_prophet`) at Dota 7.42's numbers.

pub(crate) mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{
    exorcism_end_heal, spirit_siphon_beat_damage, witchcraft_attack_damage_pct,
    witchcraft_move_speed_bp,
};
pub use kit::{
    CRYPT_SWARM, DEATH_PROPHET, DEATH_PROPHET_TALENTS, EXORCISM, HERO_DEF, SILENCE, SPIRIT_SIPHON,
    WITCHCRAFT,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff, hidden};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[CRYPT_SWARM, SILENCE, SPIRIT_SIPHON, WITCHCRAFT, EXORCISM],
    effects: &[
        dispellable_debuff(266, "modifier_death_prophet_crypt_swarm_slow"),
        dispellable_debuff(267, "modifier_death_prophet_silence"),
        buff(268, "modifier_death_prophet_spirit_siphon"),
        EffectDef {
            dispellable: false,
            ..debuff(269, "modifier_death_prophet_spirit_siphon_slow")
        },
        buff(270, "modifier_death_prophet_exorcism"),
        EffectDef {
            kept_through_death: true,
            ..hidden(271, "modifier_death_prophet_witchcraft")
        },
    ],
    data: &data::NPC_DOTA_HERO_DEATH_PROPHET,
    ability_data: data::ABILITY_ROWS,
};
