//! Razor (`npc_dota_hero_razor`), Dota 7.42.

pub mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{
    plasma_field_damage, plasma_field_radius_at, plasma_field_slow_pct, unstable_current_move_pct,
};
pub use kit::{
    EYE_OF_THE_STORM, HERO_DEF, PLASMA_FIELD, RAZOR, RAZOR_TALENTS, STATIC_LINK, STORM_SURGE,
    UNSTABLE_CURRENT,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        PLASMA_FIELD,
        STATIC_LINK,
        STORM_SURGE,
        UNSTABLE_CURRENT,
        EYE_OF_THE_STORM,
    ],
    effects: &[
        dispellable_debuff(293, "modifier_razor_plasma_field_slow"),
        buff(294, "modifier_razor_static_link_buff"),
        debuff(295, "modifier_razor_static_link_debuff"),
        dispellable_debuff(296, "modifier_razor_storm_surge_slow"),
        EffectDef {
            stack: crate::StackPolicy::Multiple,
            ..buff(297, "modifier_razor_eye_of_the_storm")
        },
        debuff(298, "modifier_razor_eye_of_the_storm_armor"),
        EffectDef {
            kept_through_death: true,
            ..buff(299, "modifier_razor_unstable_current")
        },
    ],
    data: &data::NPC_DOTA_HERO_RAZOR,
    ability_data: data::ABILITY_ROWS,
};
