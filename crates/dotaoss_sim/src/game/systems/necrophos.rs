//! Necrophos: Death Pulse, Ghost Shroud, Heartstopper Aura, Reaper's Scythe, Death Seeker, Sadist.

use dotaoss_core::ModifierKind as Mk;

use crate::engine::Entity;
use crate::game::World;

impl World {
    pub fn is_death_seeker_hidden(&self, unit: Entity) -> bool {
        self.wears(unit, Mk::DeathSeekerHide)
    }
    pub fn reapers_scythe_override(&self, fall: &crate::game::FallenBody) -> Option<(Entity, u8)> {
        if !self.is_primary_hero(fall.root) {
            return None;
        }
        self.modifiers
            .get(fall.body)?
            .active()
            .find_map(|h| match h.kind {
                Mk::ReapersScythe { level, .. } => Some((h.source?, level)),
                _ => None,
            })
    }
}
