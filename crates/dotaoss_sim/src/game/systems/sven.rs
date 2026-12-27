//! Sven's abilities: Storm Hammer, Warcry, and God's Strength.
//! Great Cleave hooks into [`World::land_strikes`], and Wrath of God is derived
//! from Sven's innate modifier in [`derive_stats`].

use dotaoss_core::{ModifierKind, ability_def};
use dotaoss_proto::AbilityId;

use crate::engine::Entity;
use crate::game::World;

impl World {
    /// Whether `unit` currently has alt-cast / autocast toggled on for `id`.
    pub fn ability_auto_cast(&self, unit: Entity, id: AbilityId) -> bool {
        self.abilities.get(unit).is_some_and(|book| {
            book.slots
                .iter()
                .any(|slot| slot.id == id && slot.auto_cast)
        })
    }
    /// Why a toggle of `held` may not go through now: turning a drafted
    /// Shadow Poison's autocast off detonates its stacks, a cast of Release
    /// that a stun, a silence or a hex refuses as it refuses any other.
    pub fn toggle_refusal(
        &self,
        unit: Entity,
        held: &crate::game::AbilityState,
    ) -> Option<dotaoss_proto::RejectReason> {
        let releases =
            held.id == AbilityId::SHADOW_POISON && held.auto_cast && self.drafted_kits.enabled;
        let release = AbilityId::SHADOW_POISON_RELEASE;
        (releases
            && ability_def(release).is_none_or(|def| !self.cast_control_allows(unit, release, def)))
        .then_some(dotaoss_proto::RejectReason::Disabled)
    }
    /// Whether `unit` is currently flying inside a Scepter Storm Hammer.
    pub fn is_stormbolt_hidden(&self, unit: Entity) -> bool {
        self.wears(unit, ModifierKind::StormboltHide)
    }
}
