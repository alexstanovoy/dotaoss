//! What an order does to the move or attack its unit stands on, so a client's order ledger and
//! the server keep one rule.

use dotaoss_proto::{AbilityId, Aim, CourierAbilityRole, ItemId, Order};

use crate::{UseSpec, ability_def, item_def};

/// Whether `order` ends the standing move or attack of the unit it is for, given the ability or
/// item in the slot it names. A move or an attack replaces the standing order itself and is not
/// asked about. A cast aimed anywhere but at its caster takes the body over; putting an item
/// down or picking one up leaves the unit standing once done; a scroll's teleport leaves it idle
/// where it lands. A cast at oneself, any other item use and the orders that do not move the
/// body (learning, buying, swapping, ...) leave it walking on. A courier's errand is a cast at
/// itself too, but it sends the courier elsewhere for good.
#[inline]
pub fn ends_standing_order(
    order: &Order,
    ability: Option<AbilityId>,
    item: Option<ItemId>,
) -> bool {
    match order {
        Order::Cast { .. } => cast_ends_standing_order(ability),
        Order::Use { .. } => use_ends_standing_order(item),
        Order::Put { .. } | Order::Take { .. } => true,
        _ => false,
    }
}

/// [`ends_standing_order`] for a cast of `ability`, whatever type the order naming it has.
pub fn cast_ends_standing_order(ability: Option<AbilityId>) -> bool {
    ability.is_some_and(|id| {
        ability_def(id).is_some_and(|def| def.aim != Aim::Own) || is_courier_errand(id)
    })
}

/// [`ends_standing_order`] for a use of `item`, whatever type the order naming it has.
pub fn use_ends_standing_order(item: Option<ItemId>) -> bool {
    item.and_then(item_def)
        .is_some_and(|def| matches!(def.effect, UseSpec::Teleport(_)))
}

/// Whether `ability` sends a courier somewhere. A courier's other abilities work while it flies on.
pub fn is_courier_errand(ability: AbilityId) -> bool {
    match crate::courier_ability_role(ability) {
        Some(
            CourierAbilityRole::ReturnToBase
            | CourierAbilityRole::GoToSecretShop
            | CourierAbilityRole::ReturnStash
            | CourierAbilityRole::TakeStash
            | CourierAbilityRole::Deliver
            | CourierAbilityRole::RetrieveAndDeliver
            | CourierAbilityRole::TransferToOther,
        ) => true,
        None
        | Some(
            CourierAbilityRole::SpeedBurst
            | CourierAbilityRole::Shield
            | CourierAbilityRole::AutoDeliver,
        ) => false,
    }
}

/// Whether `order` needs the hero standing when it names no unit: all but buying, selling (from
/// the stash), taking an item apart, locking it against combining, and crafting neutral items,
/// which a seat whose hero lies dead may still give.
pub const fn order_needs_body(order: &Order) -> bool {
    !matches!(
        order,
        Order::Buy { .. }
            | Order::Sell { .. }
            | Order::Disassemble { .. }
            | Order::SetCombineLock { .. }
            | Order::CraftNeutral { .. }
    )
}

/// Whether `order`, naming no unit, waits for its seat's hero to live again. A seat whose hero
/// lies dead with its body retained still has that body's slots and ability book, so it may also
/// swap the items it carries and learn abilities, talents and the Attribute Bonus; a seat with no
/// hero body at all may give only what [`order_needs_body`] leaves free.
pub const fn order_waits_for_hero(order: &Order, retained_body: bool) -> bool {
    order_needs_body(order)
        && !(retained_body
            && matches!(
                order,
                Order::Swap { .. }
                    | Order::Learn { .. }
                    | Order::LearnTalent { .. }
                    | Order::LearnAttributeBonus
            ))
}

/// Whether `order` waits its turn in its unit's queue when it is given queued: what the body
/// carries out (a move, an attack, a cast, a use, laying an item down or taking one up).
/// Learning, talents, buying, selling, swapping, taking items apart, locking them, cheats, the
/// Glyph and a buyback are carried out at once,
/// queued or not, and leave the queue as it is.
pub const fn order_queues(order: &Order) -> bool {
    match order {
        Order::Move { .. }
        | Order::Attack { .. }
        | Order::Cast { .. }
        | Order::Use { .. }
        | Order::Put { .. }
        | Order::Take { .. }
        | Order::MoveDirection { .. }
        | Order::Patrol { .. } => true,
        Order::Buy { .. }
        | Order::Sell { .. }
        | Order::ChooseUpgrade { .. }
        | Order::Swap { .. }
        | Order::Learn { .. }
        | Order::LearnTalent { .. }
        | Order::LearnAttributeBonus
        | Order::SwitchWard { .. }
        | Order::Disassemble { .. }
        | Order::SetCombineLock { .. }
        | Order::CraftNeutral { .. }
        | Order::ToggleAuto { .. }
        | Order::ConsumeEdda { .. } => false,
    }
}

/// Stops and holds interrupt a cast point instead of waiting behind it.
pub const fn order_halts(order: &Order) -> bool {
    matches!(
        order,
        Order::Move {
            target: dotaoss_proto::NavTarget::None
        } | Order::Attack {
            target: dotaoss_proto::AttackTarget::None
        }
    )
}

/// Casts and item uses append to a cast-point queue; other body orders replace it.
pub const fn order_is_cast(order: &Order) -> bool {
    matches!(order, Order::Cast { .. } | Order::Use { .. })
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::{AbilitySlot, ItemSlot, Order, TalentSlot};

    use super::order_waits_for_hero;

    const KEPT_BY_A_RETAINED_BODY: [Order; 4] = [
        Order::Swap {
            from: ItemSlot::of::<0>(),
            to: ItemSlot::of::<6>(),
        },
        Order::Learn {
            slot: AbilitySlot::of::<0>(),
        },
        Order::LearnTalent {
            talent: TalentSlot::of::<0>(),
        },
        Order::LearnAttributeBonus,
    ];

    #[test]
    fn a_dead_heros_retained_body_still_swaps_and_learns() {
        for order in KEPT_BY_A_RETAINED_BODY {
            assert!(!order_waits_for_hero(&order, true), "{order:?}");
        }
    }

    #[test]
    fn a_seat_without_a_hero_body_neither_swaps_nor_learns() {
        for order in KEPT_BY_A_RETAINED_BODY {
            assert!(order_waits_for_hero(&order, false), "{order:?}");
        }
    }

    #[test]
    fn a_dead_hero_still_waits_to_move() {
        let walk = Order::Move {
            target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::ZERO),
        };
        assert!(order_waits_for_hero(&walk, true));
    }
}
