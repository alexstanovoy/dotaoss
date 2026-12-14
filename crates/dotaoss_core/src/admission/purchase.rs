//! Zero-allocation purchase admission over snapshot views.

use dotaoss_proto::{Attribute, ItemId, ItemView, PlayerView, RejectReason, Team, WorldView};

use crate::{
    HeldItem, OWN_ITEM_SLOTS, PurchaseContext, bounded_purchase_parts, item_def, purchase_cost,
    purchase_order_of_checks, purchase_pool_iter, purchase_stock_available,
    purchase_upgrade_restricted, view_place_parts, view_primary_of, view_purchase_context,
};

use super::{Facts, UnknownReason, Verdict};

/// Inline stock-shelf cache capacity (covers every stock-limited item in Dota without heap
/// allocation; synthetic oversized views fall back to scanning `view.stock`).
const INLINE_STOCK_CAP: usize = 32;

pub(super) struct PreparedBuy<'a> {
    context: PurchaseContext<'a, ItemView>,
    stacks_valid: bool,
    held: [ItemId; OWN_ITEM_SLOTS],
    held_len: usize,
    primary: Option<Attribute>,
    /// Sorted by `ItemId` for this player's team: `(item, left)`.
    stock: [(ItemId, u8); INLINE_STOCK_CAP],
    stock_len: usize,
    stock_overflow: bool,
}

impl<'a> PreparedBuy<'a> {
    fn build(
        view: &WorldView,
        player: &PlayerView,
        context: PurchaseContext<'a, ItemView>,
    ) -> Self {
        let mut stacks_valid = !stacks(&context).any(|item| !purchase_facts_valid(item));
        let mut held = [ItemId(0); OWN_ITEM_SLOTS];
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
        let mut stock = [(ItemId(0), 0u8); INLINE_STOCK_CAP];
        let mut stock_len = 0;
        let mut stock_overflow = false;
        for entry in view
            .stock
            .iter()
            .take(dotaoss_proto::limits::MAX_VIEW_STOCK)
            .filter(|stock| stock.team == player.team)
        {
            // Keep the first report of each item, matching linear lookup semantics.
            if stock[..stock_len]
                .iter()
                .any(|&(item, _)| item == entry.item)
            {
                continue;
            }
            if let Some(slot) = stock.get_mut(stock_len) {
                *slot = (entry.item, entry.left);
                stock_len += 1;
            } else {
                stock_overflow = true;
                break;
            }
        }
        if !stock_overflow {
            stock[..stock_len].sort_unstable_by_key(|entry| entry.0);
        }
        Self {
            context,
            stacks_valid,
            held,
            held_len,
            primary: view_primary_of(player),
            stock,
            stock_len,
            stock_overflow,
        }
    }

    fn stock_left(&self, view: &WorldView, team: Team, id: ItemId) -> Option<u8> {
        if !self.stock_overflow {
            return self.stock[..self.stock_len]
                .binary_search_by_key(&id, |&(item, _)| item)
                .ok()
                .map(|idx| self.stock[idx].1);
        }
        view.stock
            .iter()
            .take(dotaoss_proto::limits::MAX_VIEW_STOCK)
            .find(|stock| stock.team == team && stock.item == id)
            .map(|stock| stock.left)
    }
}

impl Facts<'_> {
    pub(super) fn buy(&self, item: ItemId) -> Verdict {
        let Some(def) = self.catalogue.sold(item) else {
            return Verdict::Illegal(RejectReason::UnknownItem);
        };
        let held = self
            .player
            .upgrades
            .map(|upgrades| dotaoss_proto::HeroUpgrades {
                shard: upgrades.shard || self.waiting_shard(),
                ..upgrades
            });
        if purchase_upgrade_restricted(def, held) {
            return Verdict::Illegal(RejectReason::ItemRestricted);
        }
        if self.player.stash.is_none() || self.player.gold.is_none() {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        let build = || {
            let context = view_purchase_context(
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
        let Some(plan) = bounded_purchase_parts::<OWN_ITEM_SLOTS>(
            item,
            &prepared.held[..prepared.held_len],
            prepared.primary,
        ) else {
            return Verdict::Unknown(UnknownReason::MalformedView);
        };
        let parts = plan.wanted();
        let price = purchase_cost(parts, self.rules.free_purchases);
        let result = purchase_order_of_checks(
            self.catalogue,
            item,
            held,
            parts,
            self.player.gold.is_some_and(|gold| gold >= price),
            || view_place_parts(self.player, parts, &prepared.context),
            || {
                purchase_stock_available(parts, |id| {
                    prepared.stock_left(self.view, self.player.team, id)
                })
            },
        );
        // A missing limited shelf is hidden, even if another shelf has run out.
        if matches!(result, Ok(()) | Err(RejectReason::OutOfStock))
            && parts.iter().any(|&id| {
                item_def(id).is_some_and(|def| def.stock.is_some())
                    && prepared
                        .stock_left(self.view, self.player.team, id)
                        .is_none()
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
                .take(crate::rules::INVENTORY_SLOTS)
                .flatten()
                .any(|item| item.id == crate::SHARD_ITEM && item.mute_left == 0),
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
