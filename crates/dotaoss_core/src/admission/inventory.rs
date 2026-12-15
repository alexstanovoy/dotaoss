//! Inventory, stash, put, and take admission over snapshot views.

use dotaoss_proto::{
    EntityId, ItemId, ItemSlot, ItemView, Kit, RejectReason, SlotId, Target, Ticks, UnitKind,
    UnitView,
};

use crate::control::{Act, observed_control};
use crate::{BAG_SLOTS, OrderItemFacts, ShopAccess, SwapConditions, in_stash};

use super::readiness::{copied_bag, has_bag, has_hero_bag, illusion, item_in};
use super::{Facts, UnknownReason, Verdict};

fn stash(slot: ItemSlot) -> bool {
    in_stash(usize::from(slot.0))
}

fn item_facts(item: &ItemView) -> OrderItemFacts {
    OrderItemFacts {
        id: item.id,
        owner: item.owner,
        rune: item.rune.is_some(),
        free_charges: 0,
        fresh: false,
    }
}

impl Facts<'_> {
    pub(super) fn inventory<'a>(&'a self, body: &'a UnitView) -> InventoryContext<'a> {
        let shops = self.shop_access_for(body);
        let copied = self.copied_bag_for(body);
        InventoryContext::new(
            body,
            self.player.stash.as_deref(),
            self.player.slot,
            shops,
            self.player.respawn_left > Ticks::ZERO,
        )
        .with_dead_sellable_slots(self.player.kit.as_ref().map(|kit| kit.sellable_slots))
        .copying(copied)
    }

    pub(super) fn stash_ejection(&self, named: Option<EntityId>, slot: ItemSlot) -> Verdict {
        if named.is_some_and(|named| self.player.unit != Some(named)) {
            return Verdict::Illegal(RejectReason::NotYourUnit);
        }
        let at = usize::from(slot.0);
        if !in_stash(at) {
            return Verdict::Illegal(RejectReason::NotInBag);
        }
        let Some(stash) = self.player.stash.as_deref() else {
            return Verdict::Unknown(UnknownReason::HiddenState);
        };
        let held = stash.get(at - BAG_SLOTS).and_then(|slot| slot.as_ref());
        crate::stash_ejection_refusal(at, held.map(item_facts)).into()
    }

    pub(super) fn put(&self, body: &UnitView, slot: ItemSlot, target: Target) -> Verdict {
        if !observed_control(body).allows(Act::Transfer) {
            return Verdict::Illegal(RejectReason::Disabled);
        }
        if usize::from(slot.0) == dotaoss_proto::NEUTRAL_SLOT {
            return Verdict::Illegal(RejectReason::ItemRestricted);
        }
        if let Err(reason) = crate::put_item_refusal(
            usize::from(slot.0),
            copied_bag(self.view, body),
            item_in(body, slot).map(item_facts),
        ) {
            return Verdict::Illegal(reason);
        }
        match target {
            Target::Vector { .. } | Target::VectorUnit { .. } => {
                Verdict::Illegal(RejectReason::WrongTargetKind)
            }
            Target::None => Verdict::Legal,
            Target::Pos(_) => Verdict::Unknown(UnknownReason::DynamicGround),
            Target::Unit(id) => {
                if !self.seen(id) {
                    return Verdict::Illegal(RejectReason::UnknownTarget);
                }
                let mark = self.seen_unit(id);
                crate::put_recipient_refusal(
                    id == body.id,
                    mark.is_some_and(|mark| mark.team == self.player.team),
                    mark.zip(item_in(body, slot))
                        .is_some_and(|(mark, item)| self.receives_stack(mark, item)),
                )
                .into()
            }
        }
    }

    pub(super) fn receives(&self, body: &UnitView, item: ItemId) -> bool {
        crate::may_receive_item(
            has_bag(body) && !copied_bag(self.view, body),
            has_hero_bag(body),
            item,
        )
    }

    pub(super) fn receives_stack(&self, body: &UnitView, item: &ItemView) -> bool {
        self.receives(body, item.id)
            || (item.id == ItemId::RAPIER
                && item.owner != SlotId(u8::MAX)
                && has_bag(body)
                && !copied_bag(self.view, body)
                && body.kind == UnitKind::Courier
                && body.owner == Some(item.owner))
    }

    pub(super) fn take(&self, body: &UnitView, target: Target) -> Verdict {
        if !observed_control(body).allows(Act::Transfer) {
            return Verdict::Illegal(RejectReason::Disabled);
        }
        let Target::Unit(id) = target else {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        };
        if !self.seen(id) {
            return Verdict::Illegal(RejectReason::UnknownTarget);
        }
        crate::take_refusal(
            self.seen_rune(id).is_some(),
            body.kind == UnitKind::Hero && !illusion(body),
            self.seen_loot(id)
                .is_some_and(|loot| self.receives(body, loot.item)),
        )
        .into()
    }
}

/// Inventory admission when a caller already knows physical shop access.
/// The selected unit and stash must be from the seat's own side. Shop booleans are
/// facts from the match's shop geometry, not predictions of where the unit can walk.
pub struct InventoryContext<'a> {
    items: &'a [Option<ItemView>],
    // The outer option is slot presence; the inner option is its contents.
    town_portal: Option<&'a Option<ItemView>>,
    copied: bool,
    stash: Option<&'a [Option<ItemView>]>,
    owner: SlotId,
    shops: ShopAccess,
    seat_dead: bool,
    fallen_hero: bool,
    dead_sellable_slots: Option<u32>,
    respawning: bool,
}

impl<'a> InventoryContext<'a> {
    /// `seat_dead` describes the seat's hero, even when this selected unit is a living courier.
    #[must_use]
    pub fn new(
        unit: &'a UnitView,
        stash: Option<&'a [Option<ItemView>]>,
        owner: SlotId,
        shops: ShopAccess,
        seat_dead: bool,
    ) -> Self {
        Self {
            items: &unit.items,
            town_portal: (unit.kind == UnitKind::Hero).then_some(&unit.town_portal),
            copied: illusion(unit),
            stash,
            owner,
            shops,
            seat_dead,
            fallen_hero: false,
            dead_sellable_slots: None,
            respawning: false,
        }
    }

    /// Supplies the fallen hero's `kit.sellable_slots` bitmask so stash sales
    /// while the hero is dead distinguish post-fall items (`Legal`) from
    /// pre-fall items (`Illegal(HeroDead)`).
    #[must_use]
    pub fn with_dead_sellable_slots(mut self, slots: Option<u32>) -> Self {
        self.dead_sellable_slots = slots;
        self
    }

    /// The same context for a unit whose bag copies another's, as an illusion's does.
    fn copying(mut self, copied: bool) -> Self {
        self.copied |= copied;
        self
    }

    pub(super) fn fallen(
        kit: &'a Kit,
        stash: Option<&'a [Option<ItemView>]>,
        owner: SlotId,
    ) -> Self {
        Self {
            items: &kit.items,
            town_portal: Some(&kit.town_portal),
            copied: false,
            stash,
            owner,
            shops: ShopAccess::default(),
            seat_dead: true,
            fallen_hero: true,
            dead_sellable_slots: Some(kit.sellable_slots),
            respawning: !kit.reincarnating,
        }
    }

    fn held(&self, slot: ItemSlot) -> Option<&ItemView> {
        if stash(slot) {
            self.stash?.get(usize::from(slot.0) - BAG_SLOTS)?.as_ref()
        } else if slot == ItemSlot::TOWN_PORTAL {
            self.town_portal.and_then(|slot| slot.as_ref())
        } else {
            self.items.get(usize::from(slot.0))?.as_ref()
        }
    }

    fn unknown_stash(&self, slot: ItemSlot) -> bool {
        stash(slot) && self.stash.is_none()
    }

    pub fn switch(&self, slot: ItemSlot) -> Verdict {
        let held = self.held(slot).map(|item| item.id);
        crate::switch_refusal(usize::from(slot.0), held, self.copied).into()
    }

    pub fn swap(&self, from: ItemSlot, to: ItemSlot) -> Verdict {
        if from == ItemSlot::NEUTRAL || to == ItemSlot::NEUTRAL {
            return Verdict::Illegal(RejectReason::ItemRestricted);
        }
        if self.unknown_stash(from) || self.unknown_stash(to) {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        crate::swap_refusal(
            usize::from(from.0),
            usize::from(to.0),
            self.held(from).map(item_facts),
            self.held(to).map(item_facts),
            SwapConditions {
                copied: self.copied,
                stash_slots: self.stash.map_or(0, <[Option<ItemView>]>::len),
                stash_access: self.respawning || self.shops.base,
                has_portal: self.town_portal.is_some(),
            },
        )
        .into()
    }

    pub fn sell(&self, slot: ItemSlot) -> Verdict {
        if slot == ItemSlot::NEUTRAL {
            return Verdict::Illegal(RejectReason::ItemRestricted);
        }
        if self.unknown_stash(slot) {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        let held = self.held(slot);
        let bit_sellable =
            |mask: u32| u32::from(slot.0) < u32::BITS && (mask & (1_u32 << slot.0)) != 0;
        let at_shop = self.shops.base
            || self.shops.secret
            || (self.fallen_hero && self.dead_sellable_slots.is_some_and(bit_sellable));
        let checked: Verdict = crate::sale_refusal(
            usize::from(slot.0),
            self.copied,
            held.map(item_facts),
            self.owner,
            at_shop,
        )
        .into();
        let refund_unknown = checked == Verdict::Illegal(RejectReason::Unsellable)
            && held
                .and_then(|item| crate::item_def(item.id))
                .is_some_and(|def| def.limits.initially_sellable);
        // `sale_refusal` checks hidden `free_charges > 0` (`Unsellable`) before `HoldsRune` and
        // `NotAtShop`, so any charged stack reaching those checks has an uncertain exact reason.
        let charge_unknown = matches!(
            checked,
            Verdict::Legal | Verdict::Illegal(RejectReason::NotAtShop | RejectReason::HoldsRune)
        ) && held
            .is_some_and(|item| item.charges.is_some_and(|count| count > 0));
        if self.seat_dead && (self.fallen_hero || stash(slot)) {
            if let Some(mask) = self.dead_sellable_slots {
                if bit_sellable(mask) && (checked.is_legal() || refund_unknown) {
                    return Verdict::Legal;
                }
                if !bit_sellable(mask) && checked.is_legal() && !charge_unknown {
                    return Verdict::Illegal(RejectReason::HeroDead);
                }
            } else if checked.is_legal() {
                return Verdict::Unknown(UnknownReason::PurchaseHistory);
            }
        }
        if refund_unknown || charge_unknown {
            Verdict::Unknown(UnknownReason::PurchaseHistory)
        } else {
            checked
        }
    }

    pub fn disassemble(&self, slot: ItemSlot) -> Verdict {
        if slot == ItemSlot::NEUTRAL {
            return Verdict::Illegal(RejectReason::ItemRestricted);
        }
        let owned = self.owned_physical(slot);
        if !owned.is_legal() {
            return owned;
        }
        crate::disassembly_refusal(
            stash(slot),
            self.seat_dead,
            self.shops.base,
            self.held(slot)
                .is_some_and(|item| item.disassembly.is_some()),
        )
        .into()
    }

    pub fn lock(&self, slot: ItemSlot) -> Verdict {
        if slot == ItemSlot::NEUTRAL {
            return Verdict::Illegal(RejectReason::ItemRestricted);
        }
        let owned = self.owned_physical(slot);
        if !owned.is_legal() {
            return owned;
        }
        self.held(slot)
            .map_or(Verdict::Illegal(RejectReason::EmptySlot), |_| {
                Verdict::Legal
            })
    }

    fn owned_physical(&self, slot: ItemSlot) -> Verdict {
        if self.unknown_stash(slot) {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        crate::owned_item(
            usize::from(slot.0),
            self.copied,
            self.held(slot).map(item_facts),
            self.owner,
        )
        .map(|_| ())
        .into()
    }
}
