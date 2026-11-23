//! Sniper (`npc_dota_hero_sniper`) at Dota 7.42's numbers.

pub(crate) mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{headshot_knockback_distance, keen_scope_damage, keen_scope_per_100_milli};
pub use kit::{
    ASSASSINATE, CONCUSSIVE_GRENADE, HEADSHOT, HERO_DEF, KEEN_SCOPE, SHRAPNEL, SNIPER,
    SNIPER_TALENTS, TAKE_AIM,
};

use crate::EffectDef;
use crate::effect::{debuff, dispellable_debuff, fleeting};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        SHRAPNEL,
        HEADSHOT,
        TAKE_AIM,
        CONCUSSIVE_GRENADE,
        KEEN_SCOPE,
        ASSASSINATE,
    ],
    effects: &[
        debuff(249, "modifier_sniper_shrapnel_slow"),
        dispellable_debuff(250, "modifier_sniper_headshot_slow"),
        fleeting(251, "modifier_sniper_take_aim_bonus"),
        EffectDef {
            per_source: true,
            ..debuff(252, "modifier_sniper_assassinate")
        },
        dispellable_debuff(253, "modifier_sniper_concussive_grenade_slow"),
    ],
    data: &data::NPC_DOTA_HERO_SNIPER,
    ability_data: data::ABILITY_ROWS,
};
