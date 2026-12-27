//! Shadow Fiend's feast of souls: the haste it puts on him, the souls it
//! takes from the enemies near him, and what is left of them once it ends.
//!
//! The feast runs as Dota's does, as a modifier on its caster:
//! `ModifierKind::Feasting` for its run, then `ModifierKind::FeastLinger`.
//! Whatever takes the modifier off, running out or a basic dispel, ends that
//! phase on the next tick.

use dotaoss_core::rules;
use dotaoss_proto::{AbilityId, Inflictor};

/// What the feast's modifiers name as their inflictor.
pub const FEAST: Option<Inflictor> = Some(Inflictor::Ability(AbilityId::FEAST_OF_SOULS));

/// Enemies a feast at a level counted from zero takes souls from in all.
pub fn feast_targets(level: usize) -> usize {
    dotaoss_core::ability_rank_value(&rules::FEAST_TARGETS, level) as usize
}
