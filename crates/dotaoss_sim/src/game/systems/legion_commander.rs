//! Legion Commander (`npc_dota_hero_legion_commander`) abilities: Overwhelming Odds,
//! Press the Attack, Moment of Courage, Outfight Them! (innate), and Duel.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

use crate::engine::Entity;
use crate::game::World;

/// Maximum separation between duelists before Duel breaks early (Dota 2000u rule).
pub const DUEL_BREAK_DISTANCE: i32 = 2000;

impl World {
    /// Whether `unit` is currently inside an active Duel.
    pub fn in_duel(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::DUEL))
    }
    /// The living, targetable opponent `unit` is locked in a Duel with, if any.
    pub fn duel_opponent(&self, unit: Entity) -> Option<Entity> {
        self.modifiers.get(unit)?.active().find_map(|held| {
            if held.kind.effect_id() != Ef::DUEL {
                return None;
            }
            held.source.filter(|&opponent| {
                self.alive(opponent)
                    && !self.is_out_of_world(opponent)
                    && !self.stats.get(opponent).is_some_and(|s| s.invulnerable)
            })
        })
    }
    /// Whether `unit` is silenced by any active source other than Duel itself.
    pub fn silenced_outside_duel(&self, unit: Entity) -> bool {
        let immune = self.is_debuff_immune(unit);
        self.modifiers.get(unit).is_some_and(|m| {
            m.active().any(|h| {
                h.kind.effect_id() != Ef::DUEL
                    && !crate::game::modifier_suppressed_by_immunity(h, immune)
                    && h.kind.controls(dotaoss_core::Control::Silence)
            })
        })
    }
    /// Whether `unit` may cast Overwhelming Odds or Press the Attack during an active Duel (Dota 7.42).
    pub fn can_cast_overwhelming_odds_in_duel(&self, unit: Entity, ability: Ab) -> bool {
        matches!(ability, Ab::OVERWHELMING_ODDS | Ab::PRESS_THE_ATTACK)
            && self.in_duel(unit)
            && !self.held(unit)
            && !self.hexed(unit)
            && !self.silenced_outside_duel(unit)
    }
}
