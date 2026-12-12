use super::{OrderContext, UnknownReason, Verdict};
use bota_core::{
    HeldItem, PurchaseContext, bounded_purchase_parts, item_def, purchase_order_of_checks,
    purchase_pool_iter, purchase_stock_available,
};
use bota_proto::{Attribute, ItemId, ItemView, PlayerView, RejectReason, WorldView};

pub(super) struct PreparedBuy<'a> {
    context: PurchaseContext<'a, ItemView>,
    stacks_valid: bool,
    held: [ItemId; crate::OWN_ITEM_SLOTS],
    held_len: usize,
    primary: Option<Attribute>,
    /// Sorted by `ItemId` for this player's team: `(item, left)`.
    stock: Vec<(ItemId, u8)>,
}

impl<'a> PreparedBuy<'a> {
    fn build(
        view: &WorldView,
        player: &PlayerView,
        context: PurchaseContext<'a, ItemView>,
    ) -> Self {
        let mut stacks_valid = !stacks(&context).any(|item| !purchase_facts_valid(item));
        let mut held = [ItemId(0); crate::OWN_ITEM_SLOTS];
        let mut held_len = 0;
        if stacks_valid {
            for item in purchase_pool_iter(player.slot, stacks(&context)) {
                let Some(place) = held.get_mut(held_len) else {
                    stacks_valid = false;
                    break;
                };
                *place = item;
                held_len += 1;
            }
        }
        let mut stock: Vec<_> = view
            .stock
            .iter()
            .take(bota_proto::limits::MAX_VIEW_STOCK)
            .filter(|stock| stock.team == player.team)
            .map(|stock| (stock.item, stock.left))
            .collect();
        // Stable sort keeps the first report of each item, like a linear lookup.
        stock.sort_by_key(|entry| entry.0);
        stock.dedup_by_key(|entry| entry.0);
        Self {
            context,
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
        let build = || {
            let context = crate::shop::purchase_context_on(
                self.view,
                self.player,
                &self.shop(),
                self.rules.universal_shop,
            );
            PreparedBuy::build(self.view, self.player, context)
        };
        let rebound;
        let prepared = if self.prepared_shop() {
            self.purchase.get_or_init(build)
        } else {
            rebound = build();
            &rebound
        };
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
            crate::shop::parts_price(parts)
        };
        let result = purchase_order_of_checks(
            self.catalogue,
            item,
            held,
            parts,
            self.player.gold.is_some_and(|gold| gold >= price),
            || crate::shop::place_parts(self.player, parts, &prepared.context),
            || purchase_stock_available(parts, |id| prepared.stock_left(id)),
        );
        // A missing limited shelf is hidden, even if another shelf has run out.
        if matches!(result, Ok(()) | Err(RejectReason::OutOfStock))
            && parts.iter().any(|&id| {
                item_def(id).is_some_and(|def| def.stock.is_some())
                    && prepared.stock_left(id).is_none()
            })
        {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        result.into()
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
