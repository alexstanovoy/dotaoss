//! Conservative resource reservations for orders already issued during a cast point.
//!
//! These scheduling guards protect pending orders; a false answer is not a server admission
//! refusal. Resources may change before a queued order executes, so even true is no guarantee.

use dotaoss_core::Spends;
use dotaoss_core::admission::{
    item_in_with_neutral, mana_affordability, mana_for_costs, neutral_as_item,
};
use dotaoss_core::rules::MAX_QUEUED_ORDERS;
use dotaoss_proto::{
    AbilityId, ActionPhase, Inflictor, ItemId, ItemSlot, ItemView, Order, UnitView,
};

use crate::pseudo_queue::OwedOrders;

/// A cast that goes off before what is given now, as it spends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spent {
    Ability(AbilityId),
    Item(ItemSlot),
}

/// The cooldown an item use ahead starts when it goes off, as the server starts it: a use of an
/// item that waits by its stacks puts every stack waiting as it does on cooldown (identical items,
/// and items naming the same shared cooldown); one whose wait its user owes holds back only the
/// stacks whose wait is owed alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AheadWait {
    slot: ItemSlot,
    waits_as: ItemId,
    owed_by_user: bool,
}

impl AheadWait {
    fn of(unit: &UnitView, slot: ItemSlot, neutral: Option<&ItemView>) -> Option<Self> {
        Self::starting(slot, item_in_with_neutral(unit, slot, neutral)?)
    }

    /// The wait a use of `item` from `slot` starts; none for an item without a cooldown.
    fn starting(slot: ItemSlot, item: &ItemView) -> Option<Self> {
        let def = dotaoss_core::item_def(item.id).filter(|def| def.cooldown > 0)?;
        Some(Self {
            slot,
            waits_as: dotaoss_core::item_wait_key(item.id),
            owed_by_user: def.shared_wait,
        })
    }

    /// Whether this use, once off, holds back the stack of `def` in `slot`.
    fn holds_back(&self, slot: ItemSlot, item: &ItemView, def: &dotaoss_core::ItemDef) -> bool {
        self.slot != slot
            && self.waits_as == dotaoss_core::item_wait_key(item.id)
            && (!self.owed_by_user || def.shared_wait)
    }
}

/// What a body owes, as one snapshot of it and the seat's orders tell it.
pub struct Reservations {
    /// Whether the body stands in a cast point: an order to the body given now waits for it.
    casting: bool,
    /// The casts a cast given now waits behind: the one in hand, then those waiting, unless a
    /// move or the like waits, which the new cast replaces.
    ahead: [Option<Spent>; MAX_QUEUED_ORDERS + 1],
    /// The cooldown each item use among them starts when it goes off, by the slot it uses.
    ahead_waits: [Option<AheadWait>; MAX_QUEUED_ORDERS + 1],
    /// The mana those spend (including proportional mana loss from consuming stat-bearing items).
    ahead_mana: i64,
    /// Actual mana cost spent by casts/uses ahead (excludes stat-loss drop, which preserves ratio).
    ahead_spent_mana: i64,
    /// Whether the queue of casts is full: a cast given now is refused.
    queue_full: bool,
    /// The mana the cast in hand and the casts waiting will spend, which what goes off now
    /// must leave them.
    owed_mana: i64,
    /// The item slots the uses and puts waiting name. (The use in hand goes off with what its
    /// slot holds then, and no answer comes of it.)
    slots: u32,
    /// The slot of the item use in hand, when that use leaves it empty.
    emptied: Option<ItemSlot>,
}

impl Reservations {
    pub fn of(unit: &UnitView, owed: &OwedOrders) -> Self {
        let neutral = snapshot_neutral_item(unit);
        Self::of_with_neutral(unit, owed, neutral.as_ref())
    }

    pub fn of_with_neutral(unit: &UnitView, owed: &OwedOrders, neutral: Option<&ItemView>) -> Self {
        let cast = unit
            .action
            .filter(|action| action.phase == ActionPhase::CastPoint);
        let casting = cast.is_some();
        let mut ahead = [None; MAX_QUEUED_ORDERS + 1];
        let init_mana = i64::from(unit.mana.max(0));
        let mut sim_mana = init_mana;
        let mut sim_max_mana = i64::from(unit.max_mana.max(0));
        let mut seen_emptied = 0_u32;
        let mut ahead_spent_mana = 0_i64;
        let mut emptied = None;
        if let Some(cast) = cast {
            let in_hand = match cast.inflictor {
                Some(Inflictor::Ability(ability)) => Some(Spent::Ability(ability)),
                _ => owed.item_in_hand().map(Spent::Item),
            };
            ahead[0] = in_hand;
            if let Some(spent) = in_hand {
                fold_mana_step(
                    &mut sim_mana,
                    &mut sim_max_mana,
                    &mut ahead_spent_mana,
                    &mut seen_emptied,
                    unit,
                    neutral,
                    spent,
                );
            }
            emptied = owed
                .item_in_hand()
                .filter(|&slot| item_in_with_neutral(unit, slot, neutral).is_some_and(use_empties));
        }
        let in_hand_reserved = init_mana - sim_mana;
        let mut waiting_spent_mana = 0_i64;
        let mut slots = 0_u32;
        for (index, order) in owed.waiting().enumerate().take(MAX_QUEUED_ORDERS) {
            if let Some(spent) = spent_by(unit, order.order) {
                fold_mana_step(
                    &mut sim_mana,
                    &mut sim_max_mana,
                    &mut waiting_spent_mana,
                    &mut seen_emptied,
                    unit,
                    neutral,
                    spent,
                );
                if casting && owed.casts_waiting() {
                    ahead[index + 1] = Some(spent);
                }
            }
            if let Order::Use { slot, .. } | Order::Put { slot, .. } = order.order {
                slots |= 1_u32.checked_shl(u32::from(slot.index())).unwrap_or(0);
            }
        }
        let owed_mana = init_mana - sim_mana;
        let ahead_mana = if casting && owed.casts_waiting() {
            ahead_spent_mana += waiting_spent_mana;
            owed_mana
        } else {
            in_hand_reserved
        };
        let ahead_waits = ahead.map(|spent| match spent {
            Some(Spent::Item(slot)) => AheadWait::of(unit, slot, neutral),
            _ => None,
        });
        Self {
            casting,
            ahead,
            ahead_waits,
            ahead_mana,
            ahead_spent_mana,
            queue_full: casting && owed.casts_waiting() && owed.len() >= MAX_QUEUED_ORDERS,
            owed_mana,
            slots,
            emptied,
        }
    }

    /// Whether `unit` may cast `ability` (ready by the view) for `cost` mana when its turn comes:
    /// an immediate one goes off now and must leave the mana of what the body owes; any other
    /// is neither ahead of itself nor short of the mana those ahead spend.
    pub fn allows_cast(&self, mana: i32, ability: AbilityId, cost: i32, immediate: bool) -> bool {
        if immediate {
            return affords_reserved(mana, self.owed_mana, cost);
        }
        !self.queue_full
            && !self.ahead.contains(&Some(Spent::Ability(ability)))
            && affords_reserved(mana, self.ahead_mana, cost)
    }

    /// Whether the item in `slot` (ready by the view) may be used when its turn comes: as
    /// [`Self::allows_cast`], and the uses of it ahead leave it, off cooldown, with a charge (a use
    /// ahead of any stack that waits as it puts it on cooldown);
    /// one that wants mana missing waits only behind a cast that spends mana, which leaves
    /// more missing than the cast point regenerates.
    pub fn allows_use(&self, mana: i32, slot: ItemSlot, item: &ItemView) -> bool {
        let Some(def) = dotaoss_core::item_def(item.id) else {
            return false;
        };
        if def.immediate {
            return affords_reserved(mana, self.owed_mana, item.mana_cost());
        }
        let uses_ahead = self
            .ahead
            .iter()
            .filter(|&&spent| spent == Some(Spent::Item(slot)))
            .count();
        let held_back = self
            .ahead_waits
            .iter()
            .flatten()
            .any(|wait| wait.holds_back(slot, item, def));
        let lasts = !held_back
            && (uses_ahead == 0
                || (def.cooldown == 0
                    && !def.shared_wait
                    && match def.spends {
                        Spends::Nothing => true,
                        Spends::One => item
                            .charges
                            .is_none_or(|charges| usize::from(charges) > uses_ahead),
                        Spends::All => false,
                    }));
        !self.queue_full
            && lasts
            && affords_reserved(mana, self.ahead_mana, item.mana_cost())
            && !(def.mana_deficit && self.casting && self.ahead_spent_mana <= 0)
    }

    /// Whether the item in bag slot `slot` may be put down or handed over: an order to the
    /// body, it waits for the use in hand, which may use the last of it.
    pub fn allows_put(&self, slot: ItemSlot) -> bool {
        self.emptied != Some(slot)
    }

    /// Whether loot may be taken up: in a cast point the order would wait while a purchase,
    /// the stash or the courier may still fill the bag, so it is given once the body is free.
    pub const fn allows_take(&self) -> bool {
        !self.casting
    }

    /// Whether an order waiting names the item in `slot`, which a swap or a sale given now
    /// (they go through at once) would take from under it.
    pub fn names(&self, slot: usize) -> bool {
        u32::try_from(slot)
            .ok()
            .and_then(|shift| 1_u32.checked_shl(shift))
            .is_some_and(|mask| self.slots & mask != 0)
    }
}

fn spent_by(unit: &UnitView, order: Order) -> Option<Spent> {
    match order {
        Order::Cast { slot, .. } => unit
            .abilities
            .get(usize::from(slot.index()))
            .map(|ability| Spent::Ability(ability.id)),
        Order::Use { slot, .. } => Some(Spent::Item(slot)),
        _ => None,
    }
}

fn mana_of(unit: &UnitView, neutral: Option<&ItemView>, spent: Spent) -> i64 {
    i64::from(match spent {
        Spent::Ability(id) => unit
            .abilities
            .iter()
            .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
            .find(|ability| ability.id == id)
            .and_then(|ability| ability.mana_cost())
            .unwrap_or(0),
        Spent::Item(slot) => {
            item_in_with_neutral(unit, slot, neutral).map_or(0, |item| item.mana_cost())
        }
    })
    .max(0)
}

/// Advances simulated `(mana, max_mana)` through one queued spend: subtracts its mana cost,
/// then proportionally scales `mana` down if consuming an active stat-bearing item drops `max_mana`.
fn fold_mana_step(
    sim_mana: &mut i64,
    sim_max_mana: &mut i64,
    spent_total: &mut i64,
    seen_emptied: &mut u32,
    unit: &UnitView,
    neutral: Option<&ItemView>,
    spent: Spent,
) {
    let cost = mana_of(unit, neutral, spent);
    *spent_total += cost;
    *sim_mana = (*sim_mana - cost).max(0);
    let Spent::Item(slot) = spent else {
        return;
    };
    let active_slot = usize::from(slot.index()) < dotaoss_core::rules::INVENTORY_SLOTS
        || slot == ItemSlot::NEUTRAL;
    let bit = 1_u32.checked_shl(u32::from(slot.index())).unwrap_or(0);
    if !active_slot || (*seen_emptied & bit) != 0 || *sim_max_mana <= 0 {
        return;
    }
    let Some(item) = item_in_with_neutral(unit, slot, neutral).filter(|item| use_empties(item))
    else {
        return;
    };
    let Some(def) = dotaoss_core::item_def(item.id) else {
        return;
    };
    let lost_max = i64::from(def.carried.mana)
        + i64::from(dotaoss_core::intelligence_mana(
            def.carried.attributes.intelligence,
        ));
    if lost_max <= 0 {
        return;
    }
    *seen_emptied |= bit;
    let new_max = (*sim_max_mana - lost_max).max(0);
    *sim_mana = *sim_mana * new_max / *sim_max_mana;
    *sim_max_mana = new_max;
}

fn snapshot_neutral_item(unit: &UnitView) -> Option<ItemView> {
    neutral_as_item(unit.neutral?, unit.owner?)
}

/// Whether one use of the item leaves nothing of it in its slot.
fn use_empties(item: &ItemView) -> bool {
    dotaoss_core::item_def(item.id).is_some_and(|def| {
        def.cast_charges == 0
            && match def.spends {
                Spends::Nothing => false,
                Spends::One => item.charges.is_some_and(|charges| charges <= 1),
                Spends::All => true,
            }
    })
}

/// Whether the issue-time public mana budget covers this order after what is ahead of it.
pub fn order_mana_is_affordable(unit: &UnitView, owed: &OwedOrders, order: Order) -> bool {
    let neutral = snapshot_neutral_item(unit);
    order_mana_is_affordable_with_neutral(unit, owed, neutral.as_ref(), order)
}

/// Like [`order_mana_is_affordable`], also resolving [`ItemSlot::NEUTRAL`] against `neutral`.
pub fn order_mana_is_affordable_with_neutral(
    unit: &UnitView,
    owed: &OwedOrders,
    neutral: Option<&ItemView>,
    order: Order,
) -> bool {
    let owing = Reservations::of_with_neutral(unit, owed, neutral);
    let mana = mana_for_costs(unit);
    match order {
        Order::Cast { slot, .. } => {
            unit.abilities
                .get(usize::from(slot.index()))
                .is_some_and(|ability| {
                    let immediate =
                        dotaoss_core::ability_def(ability.id).is_some_and(|def| def.immediate());
                    ability
                        .mana_cost()
                        .is_some_and(|cost| owing.allows_cast(mana, ability.id, cost, immediate))
                })
        }
        Order::Use { slot, .. } => item_in_with_neutral(unit, slot, neutral)
            .is_some_and(|item| owing.allows_use(mana, slot, item)),
        _ => true,
    }
}

fn affords_reserved(mana: i32, reserved: i64, cost: i32) -> bool {
    let remaining = i64::from(mana) - reserved;
    i32::try_from(remaining)
        .ok()
        .is_some_and(|mana| mana_affordability(mana, cost).is_legal())
}

#[cfg(test)]
mod tests {
    use super::AheadWait;
    use dotaoss_proto::{ItemId, ItemSlot, ItemView, SlotId};

    fn a_stack(id: ItemId) -> ItemView {
        ItemView {
            id,
            level: 1,
            charges: Some(1),
            mode: None,
            aim: None,
            owner: SlotId::of::<0>(),
            dispenser: None,
            rune: None,
            expires_in: None,
            on: None,
            own: Some(dotaoss_proto::OwnItemView::default()),
        }
    }

    // Only the Blood Grenade has a cast point today, so only its uses stand in hand; the rule
    // still answers every pair as the server would once a use of the first went off.
    fn held_back(first: ItemId, second: ItemId) -> bool {
        let def = dotaoss_core::item_def(second).expect("second");
        AheadWait::starting(ItemSlot::of::<1>(), &a_stack(first))
            .is_some_and(|wait| wait.holds_back(ItemSlot::of::<0>(), &a_stack(second), def))
    }

    #[test]
    fn a_use_ahead_without_a_cooldown_holds_back_no_other_stack() {
        assert_eq!(
            dotaoss_core::item_def(ItemId::HEALING_SALVE).map(|def| def.cooldown),
            Some(0)
        );
        assert!(!held_back(ItemId::HEALING_SALVE, ItemId::HEALING_SALVE));
    }

    #[test]
    fn a_use_ahead_holds_back_identical_stacks_and_items_naming_its_shared_cooldown() {
        assert!(held_back(ItemId::BLOOD_GRENADE, ItemId::BLOOD_GRENADE));
        assert_eq!(
            dotaoss_core::item_def(ItemId::MAGIC_WAND).and_then(|def| def.wait_key),
            Some(ItemId::MAGIC_STICK)
        );
        assert!(held_back(ItemId::MAGIC_STICK, ItemId::MAGIC_WAND));
        assert!(held_back(ItemId::MAGIC_WAND, ItemId::MAGIC_STICK));
        assert!(!held_back(ItemId::MAGIC_STICK, ItemId::HEALING_SALVE));
    }

    #[test]
    fn a_wait_its_user_owes_holds_back_only_stacks_whose_wait_is_owed_alike() {
        let scroll = dotaoss_core::item_def(ItemId::TOWN_PORTAL_SCROLL).expect("scroll");
        assert!(scroll.shared_wait && scroll.cooldown > 0);
        assert!(held_back(
            ItemId::TOWN_PORTAL_SCROLL,
            ItemId::TOWN_PORTAL_SCROLL
        ));
        // An owed wait under the grenade's key: a stack that waits by its own cooldown stays ready.
        let owed = AheadWait {
            slot: ItemSlot::of::<1>(),
            waits_as: ItemId::BLOOD_GRENADE,
            owed_by_user: true,
        };
        let grenade = dotaoss_core::item_def(ItemId::BLOOD_GRENADE).expect("grenade");
        assert!(!grenade.shared_wait);
        assert!(!owed.holds_back(
            ItemSlot::of::<0>(),
            &a_stack(ItemId::BLOOD_GRENADE),
            grenade
        ));
    }

    #[test]
    fn planting_iron_branch_ahead_reserves_proportional_mana_loss_for_tp() {
        use super::{Reservations, order_mana_is_affordable};
        use crate::pseudo_queue::PseudoQueue;
        use crate::pseudo_queue::tests::dummy_body;
        use dotaoss_client_sdk::{ControlledUnit, IssuedOrder};
        use dotaoss_proto::{Aim, Order, Target, Vec2};

        let mut tp = a_stack(ItemId::TOWN_PORTAL_SCROLL);
        tp.set_mana_cost(75);
        tp.aim = Some(Aim::Point);
        let mut branch = a_stack(ItemId::IRON_BRANCH);
        branch.set_mana_cost(0);
        branch.aim = Some(Aim::Point);

        let mut body = dummy_body(75, true);
        body.max_mana = 300;
        body.action = Some(dotaoss_proto::UnitActionView {
            began: dotaoss_proto::Tick::new(0),
            phase: dotaoss_proto::ActionPhase::CastPoint,
            phase_zero: dotaoss_proto::Beat::ZERO,
            inflictor: None,
        });
        body.items[0] = Some(branch);
        body.town_portal = Some(tp);

        // Queue Iron Branch (slot 0) ahead of a 75-mana TP at exact 75/300 mana:
        // planting the branch removes +1 INT = 12 max mana, dropping current mana from 75 to 72.
        let mut queue = PseudoQueue::default();
        queue.give_with_neutral(
            1,
            IssuedOrder::hero(Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::Pos(Vec2::from_ints(100, 0)),
            }),
            1,
            &body,
            None,
        );
        let owed = queue.owed(ControlledUnit::Hero);
        let tp_order = Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Pos(Vec2::from_ints(500, 500)),
        };

        assert!(
            !order_mana_is_affordable(&body, owed, tp_order),
            "75/300 mana cannot afford 75-mana TP after planting an Iron Branch (-3 mana drop)"
        );

        // With 78/300 mana: 78 * 288 / 300 = 74 < 75 (still insufficient);
        // with 79/300 mana: 79 * 288 / 300 = 75 >= 75 (sufficient!).
        body.mana = 78;
        assert!(!order_mana_is_affordable(&body, owed, tp_order));
        body.mana = 79;
        assert!(order_mana_is_affordable(&body, owed, tp_order));
        let res = Reservations::of(&body, owed);
        assert!(res.allows_use(body.mana, ItemSlot::TOWN_PORTAL, &tp));
    }

    #[test]
    fn sequential_stat_mana_loss_two_branches_order_sensitivity_and_mana_deficit() {
        use super::{Reservations, order_mana_is_affordable};
        use crate::pseudo_queue::PseudoQueue;
        use crate::pseudo_queue::tests::dummy_body;
        use dotaoss_client_sdk::{ControlledUnit, IssuedOrder};
        use dotaoss_proto::{Aim, Order, Target, Vec2};

        let mut tp = a_stack(ItemId::TOWN_PORTAL_SCROLL);
        tp.set_mana_cost(75);
        tp.aim = Some(Aim::Point);
        let mut branch = a_stack(ItemId::IRON_BRANCH);
        branch.aim = Some(Aim::Point);
        let mango_id = dotaoss_core::item_by_key("item_enchanted_mango").expect("mango");
        let mut mango = a_stack(mango_id);
        mango.aim = Some(Aim::Own);

        let mut body = dummy_body(80, true);
        body.max_mana = 300;
        body.action = Some(dotaoss_proto::UnitActionView {
            began: dotaoss_proto::Tick::new(0),
            phase: dotaoss_proto::ActionPhase::CastPoint,
            phase_zero: dotaoss_proto::Beat::ZERO,
            inflictor: None,
        });
        body.items[0] = Some(branch);
        body.items[1] = Some(branch);
        body.items[2] = Some(mango);
        body.town_portal = Some(tp);

        // (a) 2x Iron Branch before TP at 80/300: 80 -> 76 (288) -> 72 (276) < 75 -> refused;
        // at 83/300: 83 -> 79 (288) -> 75 (276) >= 75 -> allowed!
        let mut q2 = PseudoQueue::default();
        q2.give_with_neutral(
            1,
            IssuedOrder::hero(Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::Pos(Vec2::from_ints(100, 0)),
            }),
            1,
            &body,
            None,
        );
        q2.give_with_neutral(
            2,
            IssuedOrder::hero(Order::Use {
                slot: ItemSlot::of::<1>(),
                target: Target::Pos(Vec2::from_ints(120, 0)),
            }),
            2,
            &body,
            None,
        );
        let tp_order = Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Pos(Vec2::from_ints(500, 500)),
        };
        assert!(!order_mana_is_affordable(
            &body,
            q2.owed(ControlledUnit::Hero),
            tp_order
        ));
        body.mana = 83;
        assert!(order_mana_is_affordable(
            &body,
            q2.owed(ControlledUnit::Hero),
            tp_order
        ));

        // (b) Order sensitivity at 100/300 with a 75-mana TP + Iron Branch ahead of a 24-mana cast:
        // TP (75) then Branch -> 100 - 75 = 25 -> 25 * 288 / 300 = 24 >= 24 (allowed);
        // Branch then TP (75) -> 100 * 288 / 300 = 96 -> 96 - 75 = 21 < 24 (refused!).
        body.mana = 100;
        let mut tp_then_branch = PseudoQueue::default();
        tp_then_branch.give_with_neutral(1, IssuedOrder::hero(tp_order), 1, &body, None);
        tp_then_branch.give_with_neutral(
            2,
            IssuedOrder::hero(Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::Pos(Vec2::from_ints(100, 0)),
            }),
            2,
            &body,
            None,
        );
        let res_tb = Reservations::of(&body, tp_then_branch.owed(ControlledUnit::Hero));
        assert!(res_tb.allows_cast(body.mana, dotaoss_proto::AbilityId::RAZE_NEAR, 24, false));

        let mut branch_then_tp = PseudoQueue::default();
        branch_then_tp.give_with_neutral(
            1,
            IssuedOrder::hero(Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::Pos(Vec2::from_ints(100, 0)),
            }),
            1,
            &body,
            None,
        );
        branch_then_tp.give_with_neutral(2, IssuedOrder::hero(tp_order), 2, &body, None);
        let res_bt = Reservations::of(&body, branch_then_tp.owed(ControlledUnit::Hero));
        assert!(!res_bt.allows_cast(body.mana, dotaoss_proto::AbilityId::RAZE_NEAR, 24, false));

        // (c) In Dota 7.42a, Enchanted Mango is immediate and usable at full mana.
        let res_branch_only = Reservations::of(&body, q2.owed(ControlledUnit::Hero));
        assert!(
            res_branch_only.allows_use(body.mana, ItemSlot::of::<2>(), &mango),
            "7.42a immediate Mango is usable behind 0-mana Iron Branches"
        );
    }

    #[test]
    fn reservations_keep_pending_mana_and_item_slots_until_a_halt() {
        use super::Reservations;
        use crate::pseudo_queue::PseudoQueue;
        use dotaoss_client_sdk::{ControlledUnit, IssuedOrder};
        use dotaoss_proto::{
            AbilityId, AbilityView, ActionPhase, Aim, Beat, Inflictor, ItemSlot, Order,
            OwnAbilityView, Tick, UnitActionView, UnitKind,
        };
        let mut unit = crate::session::tests::unit_row(1, UnitKind::Hero, 600);
        unit.abilities.push(AbilityView {
            id: AbilityId::RAZE_NEAR,
            level: Some(1),
            max_level: 4,
            aim: Aim::Own,
            passive: false,
            on: false,
            own: Some(OwnAbilityView {
                mana_cost: 100,
                range: Some(200),
                enabled: true,
                ..Default::default()
            }),
        });
        unit.action = Some(UnitActionView {
            began: Tick::new(0),
            phase: ActionPhase::CastPoint,
            phase_zero: Beat::ZERO,
            inflictor: Some(Inflictor::Ability(AbilityId::RAZE_NEAR)),
        });
        let mut ledger = PseudoQueue::default();
        ledger.observe(Some(&unit), None);
        ledger.give(
            1,
            IssuedOrder::hero(Order::Put {
                slot: ItemSlot::of::<2>(),
                target: dotaoss_proto::PutTarget::None,
            }),
            1,
            &unit,
        );
        let reserved = Reservations::of(&unit, ledger.owed(ControlledUnit::Hero));
        assert!(reserved.names(2));
        assert!(!reserved.allows_take());
        assert!(!reserved.allows_cast(149, AbilityId::MEAT_HOOK, 50, true));
        assert!(reserved.allows_cast(150, AbilityId::MEAT_HOOK, 50, true));
        assert!(
            !reserved.allows_cast(300, AbilityId::RAZE_NEAR, 100, false),
            "the spell in hand is ahead of itself"
        );
        ledger.give(
            2,
            IssuedOrder::hero(Order::Move {
                target: dotaoss_proto::NavTarget::None,
            }),
            2,
            &unit,
        );
        unit.action = None;
        ledger.observe(Some(&unit), None);
        let free = Reservations::of(&unit, ledger.owed(ControlledUnit::Hero));
        assert!(!free.names(2));
        assert!(free.allows_take());
        assert!(free.allows_cast(50, AbilityId::MEAT_HOOK, 50, true));
    }
}
