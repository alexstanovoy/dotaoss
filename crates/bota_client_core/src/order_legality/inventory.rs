use super::readiness::{copied_bag, has_bag, has_hero_bag, illusion};
use super::{OrderContext, UnknownReason, Verdict, item_in};
use bota_proto::{ItemId, ItemSlot, ItemView, RejectReason, Target, UnitKind, UnitView};

use bota_core::{
    BAG_SLOTS,
    control::{Act, observed_control},
    in_stash,
};

fn stash(slot: ItemSlot) -> bool {
    in_stash(usize::from(slot.0))
}

fn facts(item: &ItemView) -> bota_core::OrderItemFacts {
    bota_core::OrderItemFacts {
        id: item.id,
        owner: item.owner,
        rune: item.rune.is_some(),
        free_charges: 0,
        fresh: false,
    }
}

impl OrderContext<'_> {
    pub(super) fn inventory<'a>(&'a self, body: &'a UnitView) -> InventoryContext<'a> {
        InventoryContext::new(
            body,
            self.player.stash.as_deref(),
            self.player.slot,
            if body.kind == UnitKind::Courier {
                bota_core::courier_shop_access(&self.shop(), body.pos, body.bound)
            } else {
                bota_core::shop_access(&self.shop(), body.pos, body.bound)
            },
            self.player.respawn_left > 0,
        )
        .with_dead_sellable_slots(self.player.kit.as_ref().map(|kit| kit.sellable_slots))
        .copying(copied_bag(self.view, body))
    }

    pub(super) fn stash_ejection(
        &self,
        named: Option<bota_proto::EntityId>,
        slot: ItemSlot,
    ) -> Verdict {
        if named.is_some_and(|named| self.player.unit != Some(named)) {
            return Verdict::Illegal(RejectReason::NotYourUnit);
        }
        let at = usize::from(slot.0);
        if !bota_core::in_stash(at) {
            return Verdict::Illegal(RejectReason::NotInBag);
        }
        let Some(stash) = self.player.stash.as_deref() else {
            return Verdict::Unknown(UnknownReason::HiddenState);
        };
        let held = stash
            .get(at - bota_core::BAG_SLOTS)
            .and_then(|slot| slot.as_ref());
        bota_core::stash_ejection_refusal(at, held.map(facts)).into()
    }

    pub(super) fn put(&self, body: &UnitView, slot: ItemSlot, target: Target) -> Verdict {
        if !observed_control(body).allows(Act::Transfer) {
            return Verdict::Illegal(RejectReason::Disabled);
        }
        if let Err(reason) = bota_core::put_item_refusal(
            usize::from(slot.0),
            copied_bag(self.view, body),
            item_in(body, slot).map(facts),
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
                let mark = self.unit(id);
                bota_core::put_recipient_refusal(
                    id == body.id,
                    mark.is_some_and(|mark| mark.team == self.player.team),
                    mark.zip(item_in(body, slot))
                        .is_some_and(|(mark, item)| self.receives_stack(mark, item)),
                )
                .into()
            }
        }
    }

    fn receives(&self, body: &UnitView, item: ItemId) -> bool {
        bota_core::may_receive_item(
            has_bag(body) && !copied_bag(self.view, body),
            has_hero_bag(body),
            item,
        )
    }

    fn receives_stack(&self, body: &UnitView, item: &ItemView) -> bool {
        self.receives(body, item.id)
            || (item.id == ItemId::RAPIER
                && item.owner != bota_proto::SlotId(u8::MAX)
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
        bota_core::take_refusal(
            self.rune(id).is_some(),
            body.kind == UnitKind::Hero && !illusion(body),
            self.loot(id)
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
    owner: bota_proto::SlotId,
    shops: bota_core::ShopAccess,
    seat_dead: bool,
    fallen_hero: bool,
    dead_sellable_slots: Option<u32>,
    respawning: bool,
}

impl<'a> InventoryContext<'a> {
    /// `seat_dead` describes the seat's hero, even when this selected unit is a living courier.
    pub fn new(
        unit: &'a UnitView,
        stash: Option<&'a [Option<ItemView>]>,
        owner: bota_proto::SlotId,
        shops: bota_core::ShopAccess,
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
        kit: &'a bota_proto::Kit,
        stash: Option<&'a [Option<ItemView>]>,
        owner: bota_proto::SlotId,
    ) -> Self {
        Self {
            items: &kit.items,
            town_portal: Some(&kit.town_portal),
            copied: false,
            stash,
            owner,
            shops: Default::default(),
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
        bota_core::switch_refusal(usize::from(slot.0), held, self.copied).into()
    }

    pub fn swap(&self, from: ItemSlot, to: ItemSlot) -> Verdict {
        if self.unknown_stash(from) || self.unknown_stash(to) {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        bota_core::swap_refusal(
            usize::from(from.0),
            usize::from(to.0),
            self.held(from).map(facts),
            self.held(to).map(facts),
            bota_core::SwapConditions {
                copied: self.copied,
                stash_slots: self.stash.map_or(0, <[Option<ItemView>]>::len),
                stash_access: self.respawning || self.shops.base,
                has_portal: self.town_portal.is_some(),
            },
        )
        .into()
    }

    pub fn sell(&self, slot: ItemSlot) -> Verdict {
        if self.unknown_stash(slot) {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        let held = self.held(slot);
        let bit_sellable =
            |mask: u32| u32::from(slot.0) < u32::BITS && (mask & (1_u32 << slot.0)) != 0;
        let at_shop = self.shops.base
            || self.shops.secret
            || (self.fallen_hero && self.dead_sellable_slots.is_some_and(bit_sellable));
        let checked: Verdict = bota_core::sale_refusal(
            usize::from(slot.0),
            self.copied,
            held.map(facts),
            self.owner,
            at_shop,
        )
        .into();
        let refund_unknown = checked == Verdict::Illegal(RejectReason::Unsellable)
            && held
                .and_then(|item| bota_core::item_def(item.id))
                .is_some_and(|def| def.limits.initially_sellable);
        let charge_unknown = checked.is_legal()
            && held.is_some_and(|item| item.charges.is_some_and(|count| count > 0));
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
        let owned = self.owned_physical(slot);
        if !owned.is_legal() {
            return owned;
        }
        bota_core::disassembly_refusal(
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
        bota_core::owned_item(
            usize::from(slot.0),
            self.copied,
            self.held(slot).map(facts),
            self.owner,
        )
        .map(|_| ())
        .into()
    }
}
