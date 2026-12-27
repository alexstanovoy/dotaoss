//! Slark's abilities (Dota 7.42): Dark Pact, Pounce, Saltwater Shiv,
//! Depth Shroud (Shard), Essence Shift (Innate), and Shadow Dance (Barracuda + Active).

use dotaoss_core::ModifierKind;
use dotaoss_proto::AbilityId;

use crate::engine::Entity;
use crate::game::World;

impl World {
    pub fn entities_by(&self, pred: impl Fn(Entity) -> bool) -> Vec<Entity> {
        self.entities.iter().filter(|&e| pred(e)).collect()
    }
    pub fn put_mod(
        &mut self,
        on: Entity,
        k: impl crate::game::AbilityModifier,
        src: Entity,
        ab: AbilityId,
        d: Option<u32>,
    ) {
        self.apply_ability_mod(on, k, Some(src), ab, d);
    }
    pub fn clear_mod(&mut self, e: Entity, pred: impl Fn(ModifierKind) -> bool) {
        self.remove_modifiers_where(e, crate::game::RemovalReason::Replaced, |h| pred(h.kind));
    }
    pub fn has_mod(&self, e: Entity, pred: impl Fn(ModifierKind) -> bool) -> bool {
        self.modifiers
            .get(e)
            .is_some_and(|m| m.active().any(|h| pred(h.kind)))
    }
}
