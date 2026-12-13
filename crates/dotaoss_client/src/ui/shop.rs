//! The shop as a player uses it: what a seat holds towards a build, and the
//! quick-buy item.

use dotaoss_core::Catalogue;
use dotaoss_proto::ItemId;

use crate::shop::{self, PurchaseAvailability, held_items, primary_of};
use crate::ui::app::{App, Phase};

fn hero_primary(hero: dotaoss_proto::HeroId) -> Option<dotaoss_proto::Attribute> {
    dotaoss_core::hero_def(hero).and_then(|def| def.unit.primary)
}

impl App {
    /// The hero may move items between its kit and stash at either base,
    /// or while awaiting normal respawn. A dead courier gains no access.
    pub fn stash_accessible(&self) -> bool {
        let (Some(view), Some(player), Some(statics)) = (
            self.view(),
            self.my_slot.and_then(|slot| self.player(slot)),
            self.statics(),
        ) else {
            return false;
        };
        shop::stash_accessible(view, player, statics)
    }

    /// Physical access by one's hero or personal courier to either neutral secret shop.
    pub fn at_secret_shop(&self) -> bool {
        self.shop_context()
            .as_ref()
            .is_some_and(shop::at_secret_shop)
    }

    pub(crate) fn shop_context(
        &self,
    ) -> Option<dotaoss_core::PurchaseContext<'_, dotaoss_proto::ItemView>> {
        Some(crate::purchase_context(
            self.view()?,
            self.player(self.buyer_slot()?)?,
            self.statics()?,
        ))
    }

    /// Whether this living carrier physically reaches the match's home shop.
    pub fn unit_at_home_shop(&self, id: dotaoss_proto::EntityId) -> bool {
        self.unit_carrier(id)
            .is_some_and(|carrier| carrier.shops.base)
    }

    pub fn unit_at_secret_shop(&self, id: dotaoss_proto::EntityId) -> bool {
        self.unit_carrier(id)
            .is_some_and(|carrier| carrier.shops.secret)
    }

    pub(crate) fn unit_carrier(
        &self,
        id: dotaoss_proto::EntityId,
    ) -> Option<dotaoss_core::PurchaseCarrier<'_, dotaoss_proto::ItemView>> {
        self.view()
            .and_then(|view| view.unit(id))
            .zip(self.statics())
            .and_then(|(unit, statics)| crate::shop::purchase_carrier(unit, statics.as_ref()))
    }

    pub fn secret_shop_accessible(&self) -> bool {
        self.shop_context().as_ref().map_or_else(
            || {
                self.statics()
                    .is_some_and(|statics| statics.metadata().universal_shop)
            },
            shop::secret_shop_accessible,
        )
    }
    /// What this seat holds towards a build, and its hero's primary
    /// attribute. In the tactical phase it holds what it has queued.
    fn buyer(&self) -> (Vec<ItemId>, Option<dotaoss_proto::Attribute>) {
        let buyer = || {
            let p = self.player(self.buyer_slot()?)?;
            Some((held_items(self.view()?, p), primary_of(p)))
        };
        if self.in_tactical_phase() {
            let held = self.queued_buys.iter().map(|id| ItemId(*id)).collect();
            return (held, self.picked_hero().and_then(hero_primary));
        }
        buyer().unwrap_or_default()
    }

    /// Whether the picks are final and the match has not begun: the shop is
    /// open for choosing what to buy once it does.
    pub fn in_tactical_phase(&self) -> bool {
        self.phase == Phase::Lobby
            && self.my_slot.is_some()
            && matches!(self.lobby.pick, dotaoss_proto::PickPhase::Tactical { .. })
    }

    /// The hero this seat has picked, as the lobby tells it.
    fn picked_hero(&self) -> Option<dotaoss_proto::HeroId> {
        let slot = self.my_slot?;
        self.lobby.slots.iter().find(|s| s.slot == slot)?.hero
    }

    /// Gold left of the starting gold once the queued items are paid for.
    pub fn gold_after_queue(&self) -> i32 {
        shop::gold_after_queue(
            self.queued_buys.iter().copied().map(ItemId),
            self.picked_hero().and_then(hero_primary),
        )
    }

    /// The gold a purchase can use now: what the queued items leave in the tactical phase, the
    /// buyer's reported gold in play, zero when it is unknown.
    pub fn spendable_gold(&self) -> i32 {
        if self.in_tactical_phase() {
            return self.gold_after_queue();
        }
        self.buyer_slot()
            .and_then(|slot| self.player(slot)?.gold)
            .unwrap_or(0)
    }

    /// The items the shop offers: the match's once it began, the lobby's before (what a match
    /// started now plays with), this build's whole catalogue until either told.
    pub fn catalogue(&self) -> Catalogue {
        self.statics()
            .map(|statics| statics.catalogue())
            .or(self.lobby.catalogue)
            .unwrap_or(Catalogue::FULL)
    }

    /// Whether the shop offers an item: one sold, in the match's catalogue.
    pub fn offers(&self, item: u16) -> bool {
        self.catalogue().sold(ItemId(item)).is_some()
    }

    /// Chooses an item to buy once the match begins, if the shop offers it and the starting
    /// gold still covers it after the others.
    pub fn queue_buy(&mut self, item: u16) {
        const MAX_QUEUED_BUYS: usize = 32;
        if self.queued_buys.len() >= MAX_QUEUED_BUYS {
            return;
        }
        if !self.offers(item) {
            self.refuse(dotaoss_proto::RejectReason::UnknownItem);
            return;
        }
        if self.price_of(item).0 > self.gold_after_queue() {
            self.refuse(dotaoss_proto::RejectReason::NotEnoughGold);
            return;
        }
        self.queued_buys.push(item);
    }

    /// Takes the last choice of an item off the queue.
    pub fn unqueue_buy(&mut self, item: u16) {
        if let Some(at) = self.queued_buys.iter().rposition(|queued| *queued == item) {
            self.queued_buys.remove(at);
        }
    }

    /// Sends the first queued item as a buy order: a tick takes one order a
    /// seat, so the rest wait for the next snapshots. A refusal is shown as
    /// any other and the rest go on.
    pub fn send_next_queued_buy(&mut self) {
        if self.queued_buys.is_empty() || self.view().is_none() {
            return;
        }
        let item = self.queued_buys.remove(0);
        self.send_order(dotaoss_proto::Order::Buy { item: ItemId(item) });
    }

    /// What this seat pays for an item now, and what it costs whole.
    pub fn price_of(&self, id: u16) -> (i32, i32) {
        let (held, primary) = self.buyer();
        shop::price_of(ItemId(id), &held, primary)
    }

    /// The parts this seat still lacks for an item, in build order.
    pub fn missing_for(&self, id: u16) -> Vec<ItemId> {
        let (held, primary) = self.buyer();
        shop::missing_for(ItemId(id), &held, primary)
    }

    /// One prediction for purchase selection and presentation. Explicit Buy intents
    /// still reach the server, which authoritatively accepts or refuses them.
    pub fn purchase_availability(&self, item: u16) -> PurchaseAvailability {
        let item = ItemId(item);
        if self.in_tactical_phase() {
            let (held, primary) = self.buyer();
            return shop::tactical_purchase_availability(
                self.catalogue(),
                item,
                &held,
                primary,
                self.spendable_gold(),
            );
        }
        let (Some(view), Some(statics), Some(player)) = (
            self.view(),
            self.statics(),
            self.buyer_slot().and_then(|slot| self.player(slot)),
        ) else {
            return if self.offers(item.0) {
                PurchaseAvailability::NoBuyer
            } else {
                PurchaseAvailability::NotOffered
            };
        };
        let stock_team = self.ordering_team().or_else(|| self.fog_team());
        shop::purchase_availability_for_team(view, player, statics, item, stock_team)
    }

    pub(crate) fn refuse_purchase(&mut self, availability: PurchaseAvailability) {
        let Some(reason) = availability.rejection() else {
            return;
        };
        self.reject = Some((crate::Refused::Purchase(availability), 2.5));
        self.cue(crate::CueKind::Refused(reason), 0.8, None);
    }

    /// Replace the queue, or append a requested copy, reserving ownership once.
    pub fn set_quick_buy(&mut self, item: u16, append: bool) {
        if !self.offers(item) {
            return;
        }
        let (held, primary) = self.buyer();
        if !self.quick_buy.add(item, append, &held, primary) {
            self.reject = Some((crate::Refused::QuickBuyFull, 2.5));
            self.cue(crate::CueKind::QuickBuyFull, 0.8, None);
        }
    }

    /// Unbought components in queue order, including entries beyond the visible rows.
    pub fn quick_buy_parts(&self) -> &[u16] {
        self.quick_buy.parts()
    }

    /// Buy the first available component already allocated to the requested copies.
    pub fn quick_buy_next(&self) -> Option<u16> {
        self.quick_buy_parts()
            .iter()
            .copied()
            .find(|item| self.purchase_availability(*item) == PurchaseAvailability::Available)
    }
}
