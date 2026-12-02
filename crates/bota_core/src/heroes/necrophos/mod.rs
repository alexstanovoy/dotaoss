//! Necrophos (`npc_dota_hero_necrolyte`) at Dota 7.42's numbers.

pub mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{
    heartstopper_scepter_dps_milli, heartstopper_tick_damage, reapers_scythe_damage,
    sadist_regen_milli,
};
pub use kit::{
    DEATH_PULSE, DEATH_SEEKER, GHOST_SHROUD, HEARTSTOPPER_AURA, HERO_DEF, NECROPHOS,
    NECROPHOS_TALENTS, REAPERS_SCYTHE, SADIST,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, gathered};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        DEATH_PULSE,
        GHOST_SHROUD,
        HEARTSTOPPER_AURA,
        DEATH_SEEKER,
        SADIST,
        REAPERS_SCYTHE,
    ],
    effects: &[
        EffectDef {
            dispellable: true,
            ..buff(242, "modifier_necrolyte_ghost_shroud_active")
        },
        debuff(243, "modifier_necrolyte_ghost_shroud_aura_effect"),
        EffectDef {
            ignore_status_resistance: true,
            ..debuff(244, "modifier_necrolyte_heartstopper_aura_effect")
        },
        EffectDef {
            ignore_status_resistance: true,
            ..debuff(245, "modifier_necrolyte_reapers_scythe")
        },
        gathered(246, "modifier_necrolyte_reapers_scythe_kill_counter"),
        EffectDef {
            stack: crate::StackPolicy::Multiple,
            ..buff(247, "modifier_necrolyte_sadist_counter")
        },
        buff(248, "modifier_necrolyte_death_seeker"),
    ],
    data: &data::NPC_DOTA_HERO_NECROLYTE,
    ability_data: data::ABILITY_ROWS,
};
