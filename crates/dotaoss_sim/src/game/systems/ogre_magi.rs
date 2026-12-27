//! Ogre Magi (`npc_dota_hero_ogre_magi`): Fireblast, Ignite, Bloodlust, Unrefined Fireblast
//! (Scepter), Fire Shield (Shard), Dumb Luck (innate), and Multicast.

use dotaoss_core::{ability_def, item_def};
use dotaoss_proto::{AbilityId as Ab, Aim, ItemId, UnitKind};

use crate::engine::Entity;
use crate::game::World;

/// Returns `true` for targeted offensive items that Ogre Magi's Multicast can repeat.
/// Excludes non-multicastable items such as Helm of the Dominator / Overlord (`UseSpec::Dominate`).
pub fn is_multicastable_item(id: ItemId) -> bool {
    let Some(def) = item_def(id) else {
        return false;
    };
    def.ally.is_none()
        && matches!(def.aim, Some(Aim::Unit))
        && !matches!(def.effect, dotaoss_core::UseSpec::Dominate { .. })
}

impl World {
    /// Explicit friendly-only target validation for Bloodlust and Fire Shield (supports heroes,
    /// basic units, and buildings on the caster's team; excludes wards and couriers).
    pub fn valid_ogre_friendly_target(&self, caster: Entity, ability: Ab, on: Entity) -> bool {
        if self.team.get(on) != self.team.get(caster) {
            return false;
        }
        let Some(def) = ability_def(ability) else {
            return false;
        };
        self.kind.get(on).is_some_and(|&k| {
            !matches!(k, UnitKind::Ward | UnitKind::Courier) && def.targets.takes(k, true)
        })
    }
}
