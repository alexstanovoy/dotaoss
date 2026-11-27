//! Orders for the seat's personal courier, resolved against the latest snapshot.

use bota_core::ShopGeometry;
use bota_proto::{AbilityId, AbilitySlot, Order, Target, Team};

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
    /// [`ClientSession::order_context`].
    pub fn order(self, session: &ClientSession) -> Option<IssuedOrder> {
        let courier = session.own_courier().filter(|unit| unit.hp > 0)?;
        let order = if let Some(ability) = self.ability_id() {
            let slot = courier
                .abilities
                .iter()
                .position(|entry| entry.id == ability && entry.level > 0)?;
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
            Order::Move {
                target: Target::Pos(shop.pos),
            }
        };
        Some(IssuedOrder::courier(courier.id, order))
    }

    fn ability_id(self) -> Option<AbilityId> {
        Some(match self {
            Self::Deliver | Self::TransferItems => AbilityId::DELIVER,
            Self::Retrieve => AbilityId::TAKE_STASH,
            Self::ReturnToBase => AbilityId::RETURN_ITEMS,
            Self::SpeedBurst => AbilityId::BURST,
            Self::Shield => AbilityId::SHIELD,
            Self::GoToSecretShop => return None,
        })
    }
}

#[cfg(test)]
mod tests;
