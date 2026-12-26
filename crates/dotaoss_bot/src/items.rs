use super::Seat;
use super::{enemy, is_blocked, mode_is, pending_cast_or_use};
use dotaoss_bot_sdk::memory::Snapshot;
use dotaoss_proto::{Aim, Fixed, Inflictor, ItemSlot, Order, Target, UnitKind, UnitView};

pub(super) fn use_item(state: &Seat<'_>, snapshot: &Snapshot, own: &UnitView) -> Option<Order> {
    use dotaoss_core::{Pool, UseSpec};
    if is_blocked(own) || pending_cast_or_use(state) {
        return None;
    }
    let hp = (i64::from(own.max_hp) - i64::from(own.hp)).max(0);
    let mana = (i64::from(own.max_mana) - i64::from(own.mana)).max(0);
    let threatened = enemy(snapshot, own, UnitKind::Hero)
        .is_some_and(|unit| own.pos.within(unit.pos, Fixed::from_int(1000)));
    for slot in 0..dotaoss_proto::limits::INVENTORY_SLOTS {
        let item_slot = ItemSlot::new(u8::try_from(slot).ok()?)?;
        let Some(item) = state.item(own.id, item_slot) else {
            continue;
        };
        if Some(item.owner) != state.current_slot
            || item.charges == Some(0)
            || !item.cooldown_left().is_zero()
            || !item.mute_left().is_zero()
            || item.mana_cost().max(0) > own.mana
        {
            continue;
        }
        let Some(definition) = dotaoss_core::item_def(item.id) else {
            continue;
        };
        let active = own.effects.iter().any(|effect| {
            effect.inflictor == Some(Inflictor::Item(item.id))
                && effect.ticks_left.is_none_or(|left| !left.is_zero())
        });
        let useful = match definition.effect {
            UseSpec::Mend(mend)
                if !mend.eats_a_tree && !active && (!mend.breaks || !threatened) =>
            {
                let missing = match mend.pool {
                    Pool::Health => hp,
                    Pool::Mana => mana,
                };
                mend.total > 0 && missing * 2 >= i64::from(mend.total)
            }
            UseSpec::Bottle(drink) if !active && !threatened && item.rune.is_none() => {
                (drink.health > 0 && hp * 2 >= i64::from(drink.health))
                    || (drink.mana > 0 && mana * 2 >= i64::from(drink.mana))
            }
            UseSpec::Restore {
                hp_per_charge,
                mana_per_charge,
                ..
            } => {
                let charges = i64::from(item.charges.unwrap_or(0));
                charges > 0
                    && ((hp_per_charge > 0 && hp * 2 >= i64::from(hp_per_charge) * charges)
                        || (mana_per_charge > 0
                            && mana * 2 >= i64::from(mana_per_charge) * charges))
            }
            UseSpec::Replenish { mana: amount } => amount > 0 && mana * 2 >= i64::from(amount),
            UseSpec::Eat {
                health,
                mana: amount,
            } => {
                (health > 0 && hp * 2 >= i64::from(health))
                    || (amount > 0 && mana * 2 >= i64::from(amount))
            }
            UseSpec::Phase { .. } => mode_is(state, "retreat") && !active,
            _ => false,
        };
        if useful {
            let target = match item.aim {
                Some(Aim::Unit) => Target::Unit(own.id),
                Some(Aim::Own) => Target::None,
                _ => continue,
            };
            return Some(Order::Use {
                slot: item_slot,
                target,
            });
        }
    }
    None
}
