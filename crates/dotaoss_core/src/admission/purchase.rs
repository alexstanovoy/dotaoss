//! Zero-allocation purchase admission and reusable inline shop-state cache over snapshot views.

use dotaoss_proto::{
    Attribute, HeroUpgrades, ItemId, ItemView, PlayerView, RejectReason, Team, WorldView,
};

use crate::{
    HeldItem, OWN_ITEM_SLOTS, PurchaseContext, bounded_purchase_parts, item_def, purchase_cost,
    purchase_order_of_checks, purchase_pool_iter, purchase_stock_available,
    purchase_upgrade_restricted, view_effective_upgrades, view_place_parts, view_primary_of,
    view_purchase_context,
};

use super::{Facts, UnknownReason, Verdict};

/// Inline stock-shelf cache capacity (covers every stock-limited item in Dota without heap
/// allocation; synthetic oversized views fall back to scanning `view.stock`).
pub(super) const INLINE_STOCK_CAP: usize = 32;

/// Zero-allocation purchase snapshot cache shared between [`Facts`] admission and client shop
/// quoting.
pub struct PreparedBuy<'a> {
    context: PurchaseContext<'a, ItemView>,
    stacks_valid: bool,
    held: [ItemId; OWN_ITEM_SLOTS],
    held_len: usize,
    held_overflow: bool,
    primary: Option<Attribute>,
    effective_upgrades: Option<HeroUpgrades>,
    /// Sorted by `ItemId` for this player's team: `(item, left)`.
    stock: [(ItemId, u8); INLINE_STOCK_CAP],
    stock_len: usize,
    stock_overflow: bool,
}

impl<'a> PreparedBuy<'a> {
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "held.get_mut(held_len) succeeded so held_len < OWN_ITEM_SLOTS"
    )]
    pub fn build(
        view: &WorldView,
        player: &PlayerView,
        context: PurchaseContext<'a, ItemView>,
    ) -> Self {
        let mut stacks_valid = true;
        let mut held = [ItemId(0); OWN_ITEM_SLOTS];
        let mut held_len = 0;
        let mut held_overflow = false;
        for item in crate::view_own_stacks(view, player, false) {
            if !purchase_facts_valid(item) {
                stacks_valid = false;
            }
            if let Some(id) = purchase_pool_iter(player.slot, core::iter::once(item)).next() {
                if let Some(place) = held.get_mut(held_len) {
                    *place = id;
                    held_len += 1;
                } else {
                    held_overflow = true;
                }
            }
        }
        let (stock, stock_len, stock_overflow) = build_stock_cache(view, player.team);
        Self {
            context,
            stacks_valid,
            held,
            held_len,
            held_overflow,
            primary: view_primary_of(player),
            effective_upgrades: view_effective_upgrades(view, player),
            stock,
            stock_len,
            stock_overflow,
        }
    }

    #[must_use]
    pub const fn context(&self) -> &PurchaseContext<'a, ItemView> {
        &self.context
    }

    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "held_len is incremented only after held.get_mut(held_len) succeeds so held_len <= OWN_ITEM_SLOTS"
    )]
    pub fn held(&self) -> &[ItemId] {
        &self.held[..self.held_len]
    }

    #[must_use]
    pub const fn primary(&self) -> Option<Attribute> {
        self.primary
    }

    #[must_use]
    pub const fn effective_upgrades(&self) -> Option<HeroUpgrades> {
        self.effective_upgrades
    }

    #[must_use]
    pub const fn stacks_valid(&self) -> bool {
        self.stacks_valid && !self.held_overflow
    }

    #[must_use]
    pub const fn held_overflow(&self) -> bool {
        self.held_overflow
    }

    /// Remaining team stock for `id`, using the inline sorted cache or the bounded linear fallback
    /// when a synthetic snapshot carries more than 32 distinct team stock shelves.
    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "stock_len <= INLINE_STOCK_CAP and binary_search_by_key returns idx < stock_len"
    )]
    pub fn stock_left(&self, view: &WorldView, team: Team, id: ItemId) -> Option<u8> {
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

#[expect(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "stock_len is incremented only after stock.get_mut(stock_len) succeeds so stock_len <= INLINE_STOCK_CAP"
)]
fn build_stock_cache(
    view: &WorldView,
    team: Team,
) -> ([(ItemId, u8); INLINE_STOCK_CAP], usize, bool) {
    let mut stock = [(ItemId(0), 0u8); INLINE_STOCK_CAP];
    let mut stock_len = 0;
    let mut stock_overflow = false;
    for entry in view
        .stock
        .iter()
        .take(dotaoss_proto::limits::MAX_VIEW_STOCK)
        .filter(|stock| stock.team == team)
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
    (stock, stock_len, stock_overflow)
}

impl Facts<'_> {
    pub(super) fn buy(&self, item: ItemId) -> Verdict {
        let Some(def) = self.catalogue.sold(item) else {
            return Verdict::Illegal(RejectReason::UnknownItem);
        };
        let held = view_effective_upgrades(self.view, self.player);
        if purchase_upgrade_restricted(def, held) {
            return Verdict::Illegal(RejectReason::ItemRestricted);
        }
        if self.player.stash().is_none() || self.player.gold().is_none() {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        let prepared = self.purchase.get_or_init(|| {
            let context = view_purchase_context(
                self.view,
                self.player,
                &self.shop(),
                self.rules.universal_shop,
            );
            PreparedBuy::build(self.view, self.player, context)
        });
        if !prepared.stacks_valid() {
            return Verdict::Unknown(UnknownReason::MalformedView);
        }
        let Some(plan) =
            bounded_purchase_parts::<OWN_ITEM_SLOTS>(item, prepared.held(), prepared.primary())
        else {
            return Verdict::Unknown(UnknownReason::MalformedView);
        };
        let parts = plan.wanted();
        let price = purchase_cost(parts, self.rules.free_purchases);
        let result = purchase_order_of_checks(
            self.catalogue,
            item,
            held,
            parts,
            self.player.gold().is_some_and(|gold| gold >= price),
            || view_place_parts(self.player, parts, prepared.context()),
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
}

fn purchase_facts_valid(item: &ItemView) -> bool {
    item_def(item.id).is_some_and(|def| {
        item.selling().is_some()
            && item.locked().is_some()
            && (def.stack_limit == 0 || item.charges() <= def.stack_limit)
    })
}
