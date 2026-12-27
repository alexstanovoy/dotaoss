//! Primal Beast (`npc_dota_hero_primal_beast`) abilities: Colossal (innate),
//! Onslaught & Release, Trample, Uproar (with Scepter breaking waves), Rock Throw (Shard),
//! and Pulverize.

use dotaoss_proto::EffectId as Ef;

use crate::engine::Entity;
use crate::game::World;

/// Onslaught rush suppresses ordinary walking speed to Dota's `0.001` positive floor.
pub fn onslaught_locks_move_speed(modifiers: Option<&crate::game::Modifiers>) -> bool {
    modifiers.is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::ONSLAUGHT_RUSH))
}

impl World {
    /// Whether `entity` is currently winding up or rushing with Onslaught.
    pub fn is_onslaught_active(&self, entity: Entity) -> bool {
        self.primal_beast
            .onslaughts
            .iter()
            .any(|o| o.caster == entity)
    }
    /// Whether `entity` is currently grabbed by Primal Beast's Pulverize.
    pub fn is_pulverized(&self, entity: Entity) -> bool {
        self.primal_beast
            .pulverizes
            .iter()
            .any(|p| p.victim == entity)
    }
}
