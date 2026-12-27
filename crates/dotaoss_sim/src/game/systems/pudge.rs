//! The rot, the dismember, the meat shield and what the flesh heap keeps.

use dotaoss_core::ModifierKind;
use dotaoss_proto::{AbilityId, EffectId};

use crate::game::{ContactClock, World};

use crate::engine::Entity;

pub fn is_rot_clock(clock: &ContactClock, owner: Entity) -> bool {
    clock.source == owner && clock.ability == AbilityId::ROT && clock.effect == EffectId::ROT
}

impl World {
    /// Single source of truth for whether `caster` may aim `ability` at an ally through Aghanim's
    /// Shard: Telekinesis's throw (7.38+ removed Pudge Shard Dismember ally-swallow).
    pub fn can_swallow_ally(&self, caster: Entity, ability: AbilityId, on: Entity) -> bool {
        self.shard_throws_ally(caster, ability, on)
    }
    /// Whether `unit` is currently swallowed inside Pudge.
    pub fn is_swallowed(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|mods| {
            mods.active()
                .any(|held| matches!(held.kind, ModifierKind::Swallowed { .. }))
        })
    }
    /// Whether a unit is currently swallowed by Pudge and has passed its order lockout.
    pub fn swallowed_can_exit(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|mods| {
            mods.active()
                .any(|held| matches!(held.kind, ModifierKind::Swallowed { lock_ticks: 0 }))
        })
    }
}
