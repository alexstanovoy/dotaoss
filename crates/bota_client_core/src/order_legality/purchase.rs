use super::{OrderContext, UnknownReason, Verdict};
use bota_core::{
    Berth, HeldItem, PurchaseContext, bounded_purchase_parts, item_def, place_shop_purchase_into,
    purchase_pool_iter, purchase_stock_available,
};
use bota_proto::{Attribute, ItemId, ItemView, PlayerView, RejectReason, WorldView};

pub(super) struct PreparedBuy {
    stacks_valid: bool,
    held: [ItemId; crate::OWN_ITEM_SLOTS],
    held_len: usize,
    primary: Option<Attribute>,
    /// Sorted by `ItemId` for this player's team: `(item, left)`.
    stock: Vec<(ItemId, u8)>,
}

impl PreparedBuy {
    fn build(
        view: &WorldView,
        player: &PlayerView,
        context: &PurchaseContext<'_, ItemView>,
    ) -> Self {
        let mut stacks_valid = !stacks(context).any(|item| !purchase_facts_valid(item));
        let mut held = [ItemId(0); crate::OWN_ITEM_SLOTS];
        let mut held_len = 0;
        if stacks_valid {
            for item in purchase_pool_iter(player.slot, stacks(context)) {
                let Some(place) = held.get_mut(held_len) else {
                    stacks_valid = false;
                    break;
                };
                *place = item;
                held_len += 1;
            }
        }
        let mut indexed: Vec<(ItemId, usize, u8)> = view
            .stock
            .iter()
            .take(bota_proto::limits::MAX_VIEW_STOCK)
            .enumerate()
            .filter(|(_, stock)| stock.team == player.team)
            .map(|(idx, stock)| (stock.item, idx, stock.left))
            .collect();
        indexed.sort_unstable_by_key(|&(item, idx, _)| (item, idx));
        indexed.dedup_by_key(|entry| entry.0);
        let stock = indexed
            .into_iter()
            .map(|(item, _, left)| (item, left))
            .collect();
        Self {
            stacks_valid,
            held,
            held_len,
            primary: crate::shop::primary_of(player),
            stock,
        }
    }

    fn stock_left(&self, id: ItemId) -> Option<u8> {
        self.stock
            .binary_search_by_key(&id, |&(item, _)| item)
            .ok()
            .map(|idx| self.stock[idx].1)
    }
}

impl OrderContext<'_> {
    pub(super) fn buy(&self, item: ItemId) -> Verdict {
        let Some(def) = self.catalogue.sold(item) else {
            return Verdict::Illegal(RejectReason::UnknownItem);
        };
        let held = self
            .player
            .upgrades
            .map(|upgrades| bota_proto::HeroUpgrades {
                shard: upgrades.shard || self.waiting_shard(),
                ..upgrades
            });
        if bota_core::purchase_upgrade_restricted(def, held) {
            return Verdict::Illegal(RejectReason::ItemRestricted);
        }
        if self.player.stash.is_none() || self.player.gold.is_none() {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        let build_context = || {
            let shop = self.shop();
            crate::shop::purchase_context_on(
                self.view,
                self.player,
                &shop,
                self.rules.universal_shop,
            )
        };
        let rebound_ctx;
        let rebound_buy;
        let (context, prepared) = if self.prepared_snapshot()
            && std::ptr::eq(self.map, self.prepared_for.2)
            && self.rules == self.prepared_for.3
        {
            let ctx = self.purchase.get_or_init(build_context);
            let prep = self
                .prepared_buy
                .get_or_init(|| PreparedBuy::build(self.view, self.player, ctx));
            (ctx, prep)
        } else {
            rebound_ctx = build_context();
            rebound_buy = PreparedBuy::build(self.view, self.player, &rebound_ctx);
            (&rebound_ctx, &rebound_buy)
        };
        self.buy_with_prepared(item, context, prepared)
    }

    /// Whether the player's hero holds a Shard that waits for its option to be chosen: the kit its
    /// seat is told of while the hero lies dead, its body while it stands.
    fn waiting_shard(&self) -> bool {
        match (
            &self.player.kit,
            self.player.unit.and_then(|id| self.view.unit(id)),
        ) {
            (Some(kit), _) => kit
                .items
                .iter()
                .take(bota_core::rules::INVENTORY_SLOTS)
                .flatten()
                .any(|item| item.id == bota_core::SHARD_ITEM && item.mute_left == 0),
            (None, Some(unit)) => super::readiness::carries_shard(unit),
            (None, None) => false,
        }
    }

    fn buy_with_prepared(
        &self,
        item: ItemId,
        context: &PurchaseContext<'_, ItemView>,
        prepared: &PreparedBuy,
    ) -> Verdict {
        if !prepared.stacks_valid {
            return Verdict::Unknown(UnknownReason::MalformedView);
        }
        let Some(plan) = bounded_purchase_parts::<{ crate::OWN_ITEM_SLOTS }>(
            item,
            &prepared.held[..prepared.held_len],
            prepared.primary,
        ) else {
            return Verdict::Unknown(UnknownReason::MalformedView);
        };
        let parts = plan.wanted();
        let price = if self.rules.free_purchases {
            0
        } else {
            parts.iter().fold(0_i32, |sum, part| {
                sum.saturating_add(item_def(*part).map_or(0, |def| def.cost))
            })
        };
        if self.player.gold.is_some_and(|gold| gold < price) {
            return Verdict::Illegal(RejectReason::NotEnoughGold);
        }
        // The server's plan refuses a part past the catalogue before it places anything.
        if !self.catalogue.sells_every(parts) {
            return Verdict::Illegal(RejectReason::UnknownItem);
        }
        let mut berths = [Berth::Bag(0); bota_core::MAX_PURCHASE_TREE];
        if let Err(reason) = place_shop_purchase_into(self.player.slot, parts, context, &mut berths)
        {
            return Verdict::Illegal(reason);
        }
        purchase_stock_with_prepared(parts, prepared)
    }
}

fn purchase_stock_with_prepared(parts: &[ItemId], prepared: &PreparedBuy) -> Verdict {
    if parts.iter().any(|part| {
        item_def(*part).is_some_and(|def| def.stock.is_some())
            && prepared.stock_left(*part).is_none()
    }) {
        return Verdict::Unknown(UnknownReason::HiddenState);
    }
    Verdict::from_check(
        purchase_stock_available(parts, |id| prepared.stock_left(id)),
        RejectReason::OutOfStock,
    )
}

fn stacks<'a>(context: &'a PurchaseContext<'_, ItemView>) -> impl Iterator<Item = &'a ItemView> {
    context
        .hero
        .iter()
        .flat_map(|carrier| carrier.bag.slots.iter())
        .chain(context.stash.slots)
        .chain(
            context
                .courier
                .iter()
                .flat_map(|carrier| carrier.bag.slots.iter()),
        )
        .flatten()
}

fn purchase_facts_valid(item: &ItemView) -> bool {
    item_def(item.id).is_some_and(|def| {
        item.selling.is_some()
            && item.locked.is_some()
            && (def.stack_limit == 0 || item.charges() <= def.stack_limit)
    })
}
