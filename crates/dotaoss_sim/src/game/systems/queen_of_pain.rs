//! Queen of Pain's abilities: Shadow Strike, Blink, Scream of Pain, Sonic Wave, and Succubus.

use dotaoss_core::{ModifierKind, Talent, rules};
use dotaoss_proto::AbilityId;

use crate::engine::Entity;
use crate::game::World;

impl World {
    /// Bonus attack speed granted by L10 talent (`+35`) when attacking a unit with Shadow Strike.
    pub fn shadow_strike_attack_speed_bonus(
        &self,
        attacker: Entity,
        target: Option<Entity>,
    ) -> i32 {
        let Some(target) = target else {
            return 0;
        };
        let has_t = self
            .abilities
            .get(attacker)
            .is_some_and(|b| b.has_talent(Talent::ShadowStrikeAttackSpeed));
        let struck = has_t
            && self.modifiers.get(target).is_some_and(|m| {
                let debuff_immune = crate::game::has_debuff_immunity(m);
                m.active().any(|h| {
                    matches!(h.kind, ModifierKind::ShadowStrike { .. })
                        && !crate::game::modifier_suppressed_by_immunity(h, debuff_immune)
                })
            });
        if struck {
            self.talented(attacker, rules::SHADOW_STRIKE_ATTACK_SPEED_VALUE, 0)
                .trunc()
        } else {
            0
        }
    }
    /// Whether `entity` has an active (unbroken) Succubus innate.
    pub fn has_active_succubus(&self, entity: Entity) -> bool {
        self.wears(entity, ModifierKind::Succubus)
            && self.passive_active(entity, AbilityId::SUCCUBUS)
    }
    /// Proximity-scaled Succubus spell lifesteal as a ratio in percentage points.
    pub fn succubus_lifesteal_pct_ratio(&self, caster: Entity, victim: Entity) -> (i64, i64) {
        let (Some(from), Some(to)) = (self.pos(caster), self.pos(victim)) else {
            return (i64::from(rules::SUCCUBUS_FAR_LIFESTEAL_PCT), 1);
        };
        let distance = from.distance_squared(to).isqrt();
        let close = self.ability_reach(caster, AbilityId::SUCCUBUS, rules::SUCCUBUS_CLOSE_RADIUS);
        let far = self.ability_reach(caster, AbilityId::SUCCUBUS, rules::SUCCUBUS_MAX_RADIUS);
        dotaoss_core::heroes::queen_of_pain::formulas::succubus_lifesteal_pct_ratio(
            distance,
            i64::from(close.raw),
            i64::from(far.raw),
            rules::SUCCUBUS_CLOSE_LIFESTEAL_PCT,
            rules::SUCCUBUS_FAR_LIFESTEAL_PCT,
        )
    }
}
