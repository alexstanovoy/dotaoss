//! Rubick (`npc_dota_hero_rubick`): Telekinesis with Telekinesis Land and Land Self, Fade Bolt and
//! Arcane Supremacy. Spell Steal lives in `rubick_steal.rs`, the innate Curiosity in
//! `rubick_curiosity.rs`.

use dotaoss_core::{ModFlags, ModifierKind};
use dotaoss_proto::EffectId as Ef;

pub const fn telekinesis_stun(effect: Ef) -> dotaoss_core::DeltaModifier {
    ModifierKind::state(effect, ModFlags::STUNNED.and(ModFlags::PHASED))
}
