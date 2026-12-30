//! Centaur Warrunner (`npc_dota_hero_centaur`) abilities: Hoof Stomp, Double Edge,
//! Retaliate, Work Horse & Hitch a Ride (Scepter), Stampede, and Horsepower (innate).

use dotaoss_core::ModFlags;
use dotaoss_proto::{AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed};

use crate::engine::Entity;
use crate::game::{Hit, World};

/// What `stacks` of `each` tenths come to.
pub fn whole_tenths(stacks: u16, each: i16) -> Fixed {
    Fixed::from_ratio(i32::from(stacks) * i32::from(each), 10)
}

impl crate::game::Retaliation {
    /// The blow Retaliate strikes back at `attacker` once its attack hit: reflected damage,
    /// through debuff immunity.
    pub fn blow(self, attacker: Entity) -> Hit {
        let mut back = Hit::spell_damage(
            Some(self.holder),
            dotaoss_core::Credit::Ability(Ab::RETALIATE),
            attacker,
            self.damage,
            Dk::Physical,
        )
        .unamplified();
        back.pierces_immunity = true;
        back.reflected = true;
        back
    }
}

impl World {
    /// Whether `unit` is currently riding inside a Centaur Hitch a Ride cart (past its air toss).
    pub fn is_cart_passenger(&self, unit: Entity) -> bool {
        self.centaur
            .carts
            .iter()
            .any(|c| c.passenger == unit && !c.tossing)
    }

    /// Projected vertical lift while `unit` rides inside Centaur's Hitch a Ride cart.
    pub fn cart_forced_view(&self, unit: Entity) -> Option<dotaoss_proto::ForcedView> {
        self.is_cart_passenger(unit)
            .then_some(dotaoss_proto::ForcedView {
                phase: dotaoss_proto::ForcedPhase::Airborne,
                height: Fixed::from_int(
                    dotaoss_core::engine_constants::CENTAUR_CART_PASSENGER_HEIGHT,
                ),
                inflictor: Some(dotaoss_proto::Inflictor::Ability(Ab::CENTAUR_MOUNT)),
            })
    }
    /// Whether `unit`'s attack-immunity comes solely from riding Centaur's Hitch a Ride cart,
    /// where the passenger remains able to attack normally (Dota 7.42a build 6997).
    pub fn cart_only_ethereal(&self, unit: Entity) -> bool {
        if !self.is_cart_passenger(unit) {
            return false;
        }
        let immune = self.is_debuff_immune(unit);
        !self.modifiers.get(unit).is_some_and(|mods| {
            mods.working(immune).any(|held| {
                held.kind.effect_id() != Ef::CENTAUR_CART
                    && (held
                        .kind
                        .held_states()
                        .contains(dotaoss_core::State::ETHEREAL)
                        || crate::game::checked_item_modifier(held.kind)
                            .is_some_and(|t| t.flags.has(ModFlags::ETHEREAL)))
            })
        })
    }
}
