//! What debuff immunity and the spell shield mean for choosing a target.

use dotaoss_core::rules;
use dotaoss_proto::AbilityId;

use crate::engine::Entity;
use crate::game::World;

impl World {
    /// Whether Debuff Immunity currently blocks an instant non-modifier effect on `target`.
    #[must_use]
    pub fn blocks_instant_effect(&self, target: Entity, pierces_immunity: bool) -> bool {
        !pierces_immunity
            && (self.is_debuff_immune(target)
                || self.def.get(target).is_some_and(|def| def.0.spell_immune))
    }

    /// Resolves and validates a unit target for an ability cast; returns `(target, is_ally)`.
    pub fn resolve_ability_unit_target(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: dotaoss_proto::Target,
        range: Option<i32>,
        pierces_immunity: bool,
    ) -> Option<(Entity, bool)> {
        let dotaoss_proto::Target::Unit(id) = target else {
            return None;
        };
        let on = self.of_wire(id).filter(|&u| self.alive(u))?;
        let (side, t_side, kind, def) = (
            self.team.get(caster).copied()?,
            self.team.get(on).copied()?,
            self.kind.get(on).copied()?,
            dotaoss_core::ability_def(ability)?,
        );
        let ally = t_side == side;
        let redirected = self.planar_redirect == Some((caster, ability));
        if self.wraith_delay_refuses(on, ability)
            || (!redirected && ally && on != caster && self.blocks_ally_targeting(on))
            || (!self.unrestricted_cast_target() && !self.can_see_of(caster, on))
            || (!redirected && !def.targets.takes(kind, ally))
            || self.is_spell_blocked(on, pierces_immunity || ally)
        {
            return None;
        }
        if !self.unrestricted_cast_target()
            && let Some(r) = range
            && !self.within_reach(
                caster,
                on,
                rules::units(
                    self.reach_of(caster, r) + dotaoss_core::ability_cast_range_buffer(ability),
                ),
            )
        {
            return None;
        }
        Some((on, ally))
    }
}
