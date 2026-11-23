//! Crystal Maiden (`npc_dota_hero_crystal_maiden`) at Dota 7.42's numbers.

pub(crate) mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{
    brilliance_aura_regen_hundredths, freezing_field_explosions_due,
    freezing_field_total_explosions, frostbite_beats_due, frostbite_tick_damage,
    glacial_guard_barrier_amount, glacial_guard_barrier_pct,
};
pub use kit::{
    BRILLIANCE_AURA, CRYSTAL_CLONE, CRYSTAL_CLONE_UNIT, CRYSTAL_MAIDEN, CRYSTAL_MAIDEN_TALENTS,
    CRYSTAL_NOVA, FREEZING_FIELD, FREEZING_FIELD_STOP, FROSTBITE, GLACIAL_GUARD, HERO_DEF,
};

use crate::EffectDef;
use crate::effect::{buff, debuff};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        CRYSTAL_NOVA,
        FROSTBITE,
        BRILLIANCE_AURA,
        CRYSTAL_CLONE,
        GLACIAL_GUARD,
        FREEZING_FIELD,
        FREEZING_FIELD_STOP,
    ],
    effects: &[
        EffectDef {
            dispellable: true,
            ..debuff(300, "modifier_crystal_maiden_crystal_nova")
        },
        EffectDef {
            dispellable: true,
            ..buff(301, "modifier_crystal_maiden_crystal_nova_barrier")
        },
        EffectDef {
            dispellable: true,
            ..debuff(302, "modifier_crystal_maiden_frostbite")
        },
        buff(303, "modifier_crystal_maiden_brilliance_aura_effect"),
        buff(304, "modifier_crystal_maiden_freezing_field"),
        EffectDef {
            dispellable: true,
            ..debuff(305, "modifier_crystal_maiden_freezing_field_slow")
        },
        buff(306, "modifier_crystal_maiden_crystal_clone_statue"),
    ],
    data: &data::NPC_DOTA_HERO_CRYSTAL_MAIDEN,
    ability_data: data::ABILITY_ROWS,
};
