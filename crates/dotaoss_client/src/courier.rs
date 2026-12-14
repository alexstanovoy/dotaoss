//! Orders for the seat's personal courier, resolved against the latest snapshot.

use dotaoss_core::{ShopGeometry, rules};
use dotaoss_proto::{AbilityId, AbilitySlot, CourierAbilityRole, Fixed, Order, Target, Team, Vec2};

use crate::{ClientSession, IssuedOrder};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CourierCommand {
    /// Deliver the courier's cargo to its owner.
    Deliver,
    /// Fetch stash items and deliver them to the hero.
    Retrieve,
    /// Return to base and put the cargo back in the stash.
    ReturnToBase,
    /// Move to the announced secret shop closest to the courier's home fountain.
    GoToSecretShop,
    SpeedBurst,
    Shield,
    /// Transfer the courier's cargo to its owner, using the delivery ability.
    TransferItems,
}

impl CourierCommand {
    /// Resolves an order for the living courier. A missing destination or unlearned
    /// ability yields `None`. Admission and cooldown can be checked with
    /// [`ClientSession::admission_facts`].
    pub fn order(self, session: &ClientSession) -> Option<IssuedOrder> {
        let courier = session.own_courier().filter(|unit| unit.hp > 0)?;
        let order = if let Some((role, fallback_id)) = self.ability_role() {
            let slot = courier.abilities.iter().position(|entry| {
                let matches_role = match entry.courier_role {
                    Some(entry_role) => entry_role == role,
                    None => entry.id == fallback_id,
                };
                matches_role && entry.level.is_some_and(|level| level > 0)
            })?;
            Order::Cast {
                slot: AbilitySlot(u8::try_from(slot).ok()?),
                target: Target::None,
            }
        } else {
            let statics = session.statics();
            let anchor = statics.shop_fountains()[usize::from(courier.team == Team::Dire)];
            let shop = statics
                .secret_shops()
                .iter()
                .min_by_key(|shop| shop.pos.distance_squared(anchor))?;
            // Dota 7.40+ (`CDOTA_Ability_Courier_GoToSecretShop`): flying couriers park at a
            // hidden cliff/tree offset within Secret Shop reach rather than on top of the shop.
            let dest = if courier.level >= rules::COURIER_FLYING_LEVEL {
                let (dx, dy) = if courier.team == Team::Dire {
                    (28_263, 13_301)
                } else {
                    (-31_423, 10_024)
                };
                let max = Fixed::from_int(rules::MAP_SIZE);
                Vec2 {
                    x: (shop.pos.x + Fixed::from_ratio(dx, 100)).clamp(Fixed::ZERO, max),
                    y: (shop.pos.y + Fixed::from_ratio(dy, 100)).clamp(Fixed::ZERO, max),
                }
            } else {
                shop.pos
            };
            Order::Move {
                target: Target::Pos(dest),
            }
        };
        Some(IssuedOrder::courier(courier.id, order))
    }

    fn ability_role(self) -> Option<(CourierAbilityRole, AbilityId)> {
        Some(match self {
            Self::Deliver | Self::TransferItems => {
                (CourierAbilityRole::Deliver, AbilityId::DELIVER)
            }
            Self::Retrieve => (CourierAbilityRole::TakeStash, AbilityId::TAKE_STASH),
            Self::ReturnToBase => (CourierAbilityRole::ReturnToBase, AbilityId::RETURN_ITEMS),
            Self::SpeedBurst => (CourierAbilityRole::SpeedBurst, AbilityId::BURST),
            Self::Shield => (CourierAbilityRole::Shield, AbilityId::SHIELD),
            Self::GoToSecretShop => return None,
        })
    }
}

#[cfg(test)]
mod tests;
