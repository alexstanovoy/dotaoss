//! Earthshaker (`npc_dota_hero_earthshaker`), Dota 7.42.

pub(crate) mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::slugger_body_damage;
pub use kit::{
    AFTERSHOCK, EARTHSHAKER, EARTHSHAKER_TALENTS, ECHO_SLAM, ENCHANT_TOTEM, FISSURE, HERO_DEF,
    SLUGGER,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, fleeting};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[FISSURE, ENCHANT_TOTEM, AFTERSHOCK, ECHO_SLAM, SLUGGER],
    effects: &[
        EffectDef {
            strong_dispellable: true,
            ..debuff(236, "modifier_earthshaker_fissure_stun")
        },
        EffectDef {
            dispellable: false,
            ..buff(237, "modifier_earthshaker_fissure_shard_pathing")
        },
        fleeting(238, "modifier_earthshaker_enchant_totem"),
        EffectDef {
            dispellable: false,
            ..buff(239, "modifier_earthshaker_enchant_totem_leap")
        },
        EffectDef {
            strong_dispellable: true,
            ..debuff(240, "modifier_earthshaker_aftershock")
        },
        EffectDef {
            dispellable: false,
            kept_through_death: true,
            ..buff(241, "modifier_earthshaker_slugger")
        },
    ],
    data: &data::NPC_DOTA_HERO_EARTHSHAKER,
    ability_data: data::ABILITY_ROWS,
};
