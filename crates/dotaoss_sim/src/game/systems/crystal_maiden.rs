//! Crystal Maiden's abilities: Crystal Nova, Frostbite, Arcane Aura, Freezing Field,
//! Shard Crystal Clone, and innate Glacial Guard.

use dotaoss_core::ModifierKind as Mk;
use dotaoss_proto::AbilityId as Ab;

use crate::engine::Entity;
use crate::game::World;

impl World {
    pub fn has_freezing_field(&self, u: Entity) -> bool {
        self.modifiers.get(u).is_some_and(|m| {
            m.active()
                .any(|h| matches!(h.kind, Mk::FreezingField { .. }))
        })
    }
    pub fn can_frostbite_own_clone(&self, cm: Entity, ab: Ab, u: Entity) -> bool {
        ab == Ab::FROSTBITE && self.is_own_clone(cm, u)
    }
    pub fn is_crystal_clone_entity(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|d| core::ptr::eq(d.0, &dotaoss_core::CRYSTAL_CLONE_UNIT))
            || self.modifiers.get(entity).is_some_and(|m| {
                m.active()
                    .any(|h| matches!(h.kind, Mk::CrystalCloneStatue { .. }))
            })
    }
    pub fn put_cm(
        &mut self,
        on: Entity,
        kind: impl crate::game::AbilityModifier,
        cm: Entity,
        ab: Ab,
        dur: u32,
    ) {
        self.lay_mod(on, kind, cm, ab, dur);
    }
}
