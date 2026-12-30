//! Dawnbreaker (`npc_dota_hero_dawnbreaker`) abilities: Break of Dawn (innate),
//! Starbreaker, Celestial Hammer & Converge, Luminosity, and Solar Guardian & Land.

use dotaoss_core::{isqrt64, rules};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Vec2};

use crate::engine::Entity;
use crate::game::{HammerPhase, World};
use dotaoss_core::heroes::dawnbreaker::data::DAWNBREAKER_LUMINOSITY_V as LUMINOSITY_V;

/// Whether what moved `from` one spot `to` another leaves a flare there: half a flare's radius
/// from the last one, and the first at once.
pub fn flare_due(travelled: &mut Fixed, flare_radius: i32, from: Vec2, to: Vec2) -> bool {
    let step = isqrt64((to - from).length_squared());
    *travelled += Fixed { raw: step as i32 };
    let due = step > 0 && *travelled >= rules::units(flare_radius) / Fixed::from_int(2);
    if due {
        *travelled = Fixed::ZERO;
    }
    due
}

impl World {
    /// Whether `entity` is currently in a Dawnbreaker movement-locking state (non-Shard
    /// Starbreaker, Converge pull, or airborne Solar Guardian) where normal `Order::Move`
    /// walking must not stack onto the spell's movement.
    pub fn blocks_normal_walk_dawnbreaker(&self, entity: Entity) -> bool {
        self.dawnbreaker
            .starbreakers
            .iter()
            .any(|s| s.caster == entity && !s.shard)
            || self
                .dawnbreaker
                .hammers
                .iter()
                .any(|h| h.owner == entity && h.phase == HammerPhase::Converging)
            || self
                .dawnbreaker
                .guardians
                .iter()
                .any(|g| g.owner == entity && g.airborne)
    }
    /// Whether `entity` is currently channelling Solar Guardian, which cannot be cancelled by
    /// player orders.
    pub fn is_channelling_solar_guardian(&self, entity: Entity) -> bool {
        matches!(
            self.action.get(entity).map(|a| a.state),
            Some(crate::game::ActionState::CastAbility {
                slot,
                phase: crate::game::ActionPhase::During { .. },
                ..
            }) if self.ability_in(entity, slot) == Ab::SOLAR_GUARDIAN
        )
    }

    /// Whether `entity` is currently airborne in Solar Guardian flight.
    pub fn is_airborne_solar_guardian(&self, entity: Entity) -> bool {
        self.dawnbreaker
            .guardians
            .iter()
            .any(|g| g.owner == entity && g.airborne)
    }
    /// E — Luminosity crit multiplier lookup for `strike.rs` highest-crit resolution.
    pub fn apply_luminosity_crit(
        &self,
        attacker: Entity,
        on: Entity,
        boost: &mut super::strike::Boost,
    ) {
        if !self.passive_active(attacker, Ab::LUMINOSITY)
            || self.wears_illusion(attacker)
            || !self.foes(attacker, on)
        {
            return;
        }
        let lvl = self.carried_level(attacker, Ab::LUMINOSITY);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1);
        let needed = self
            .lv_int(attacker, &LUMINOSITY_V.attack_count, idx)
            .max(1) as u16;
        let stacks = self.stacks_of(attacker, Ef::LUMINOSITY_BUFF);
        if stacks >= needed {
            let mult = self.lv_int(attacker, &LUMINOSITY_V.bonus_damage, idx);
            if mult > boost.crit_pct {
                boost.crit_pct = mult;
            }
            boost.critical = true;
        }
    }
}
