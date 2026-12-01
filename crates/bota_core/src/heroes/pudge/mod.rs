//! Pudge: the hook, the rot, the meat shield, the flesh heap and the
//! dismember.

pub mod data;
mod formulas;
mod kit;
pub(crate) mod numbers;

pub use formulas::*;
pub use kit::*;

use crate::EffectDef;
use crate::effect::{buff, debuff, gathered, hidden};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[MEAT_HOOK, ROT, FLESH_HEAP, DISMEMBER, MEAT_SHIELD],
    effects: &[
        gathered(10, "modifier_pudge_innate_graft_flesh"),
        // Burns whoever wears it: the enemies in it and, never to death, its owner.
        EffectDef {
            ignore_status_resistance: true,
            ..debuff(16, "modifier_pudge_rot")
        },
        buff(57, "modifier_pudge_flesh_heap_block"),
        EffectDef {
            strong_dispellable: true,
            ..debuff(58, "modifier_pudge_dismember")
        },
        hidden(100, "modifier_pudge_meat_hook_followthrough"),
        buff(137, "modifier_pudge_swallow_hide"),
    ],
    data: &data::NPC_DOTA_HERO_PUDGE,
    ability_data: data::ABILITY_ROWS,
};
