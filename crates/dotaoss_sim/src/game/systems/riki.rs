//! Riki: Smoke Screen, Blink Strike, Tricks of the Trade, Cloak and Dagger, and innate Backstab.

use dotaoss_core::rules::*;
use dotaoss_core::{ItemPotency, ModifierKind as Mk};

use crate::engine::Entity;
use crate::game::World;

impl World {
    pub fn cloak_fade(level: u8) -> u16 {
        CLOAK_AND_DAGGER_FADE_TICKS[usize::from(level.saturating_sub(1)).min(2)] as u16
    }
    pub fn blocks_ally_targeting(&self, target: Entity) -> bool {
        if self.is_untargetable(target) {
            return true;
        }
        let blk = |k| {
            matches!(
                k,
                Mk::SmokeScreen {
                    block_targeting: true,
                    ..
                }
            )
        };
        self.modifiers
            .get(target)
            .is_some_and(|m| m.active().any(|h| blk(h.kind)))
    }
    pub fn tricks_duration_ticks(&self, caster: Entity, target: dotaoss_proto::Target) -> u32 {
        let extra = if self.has_scepter(caster) && matches!(target, dotaoss_proto::Target::Unit(_))
        {
            TRICKS_OF_THE_TRADE_SCEPTER_DURATION_TICKS
        } else {
            0
        };
        TRICKS_OF_THE_TRADE_CHANNEL_TICKS + extra
    }
    pub fn tricks_channel_ticks(
        &self,
        caster: Entity,
        ability: dotaoss_proto::AbilityId,
        target: dotaoss_proto::Target,
    ) -> Option<u32> {
        (ability == dotaoss_proto::AbilityId::TRICKS_OF_THE_TRADE)
            .then(|| self.tricks_duration_ticks(caster, target))
    }
    pub fn backstab_potency(&self, a: Entity, d: Entity, base: ItemPotency) -> ItemPotency {
        if !self.can_backstab(a, d)
            || (!self.wears(a, Mk::TricksOfTheTradePhase) && !self.is_backstab_angle(a, d))
        {
            return base;
        }
        let lvl = self.level.get(a).map_or(1, |l| l.0.max(1));
        let bonus = dotaoss_core::backstab_bonus_potency_bp(lvl).max(0) as u16;
        ItemPotency::from_bp(base.basis_points().saturating_add(bonus))
    }
}
