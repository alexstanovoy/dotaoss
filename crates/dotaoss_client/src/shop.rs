//! The shop as a client reads it: what is sold, what a seat pays for an item and what it still
//! lacks to build one, and whether a purchase fits, all by dotaoss_core's rules, the ones the
//! server buys by.

mod quickbuy;
pub use quickbuy::{MAX_QUICK_BUY_TARGETS, QuickBuyQueue};
#[cfg(test)]
mod tests;

use core::fmt;
use core::ops::Deref;

use dotaoss_core::{
    Berth, Catalogue, MAX_PURCHASE_TREE, PurchaseCarrier, PurchaseContext, Shelf, ShopAccess,
    bounded_purchase_parts, hero_def, place_shop_purchase_into, purchase_pool, purchase_pool_iter,
    purchase_stock_available, purchase_upgrade_restricted, shop_access, sold,
};
use dotaoss_proto::{
    Attribute, ItemId, ItemView, PlayerView, RejectReason, SlotId, Team, UnitKind, UnitView,
    WorldView,
};

use crate::MatchStatic;

/// Whether this seat can buy an item now, including its remaining components.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PurchaseAvailability {
    Available,
    NoBuyer,
    NotOffered,
    InsufficientGold,
    OutOfStock,
    /// The required shops or storage berths cannot receive all missing parts.
    NoPlacement,
    NoShop,
    NothingToBuy,
    /// Blocked by a permanent-upgrade restriction (e.g. already owns Aghanim's Shard).
    Restricted,
}

impl PurchaseAvailability {
    pub fn rejection(self) -> Option<RejectReason> {
        use RejectReason as Why;
        Some(match self {
            Self::Available | Self::NoBuyer => return None,
            Self::NotOffered => Why::UnknownItem,
            Self::InsufficientGold => Why::NotEnoughGold,
            Self::OutOfStock => Why::OutOfStock,
            Self::NoPlacement => Why::InventoryFull,
            Self::NoShop => Why::NotAtShop,
            Self::NothingToBuy => Why::NothingToBuy,
            Self::Restricted => Why::ItemRestricted,
        })
    }
}

/// Every item the shop of a match on `catalogue` sells, in id order: neither retired nor
/// unbuyable, and in the catalogue ([`MatchStatic::catalogue`](crate::MatchStatic::catalogue)).
pub fn sold_items(catalogue: Catalogue) -> impl Iterator<Item = ItemId> {
    catalogue.sold_items()
}

/// Every item that counts toward a seat's purchase, for [`price_for`]: the seat's own stacks,
/// not marked for sale, in its hero's bag (the kit it carried while it lies dead), its stash and
/// its courier, as the server buys. As in Dota, a purchase counts everything the player owns.
pub fn held_items(view: &WorldView, p: &PlayerView) -> Vec<ItemId> {
    let [hero, courier] = carriers(view, p);
    let bag = hero
        .map(|u| u.items.as_slice())
        .or_else(|| p.kit.as_ref().map(|kit| kit.items.as_slice()))
        .unwrap_or_default();
    let courier = courier_items(courier, p).unwrap_or_default();
    purchase_pool(
        p.slot,
        bag.iter()
            .chain(p.stash.iter().flatten())
            .chain(courier)
            .flatten(),
    )
}

/// What the shop asks for one item whole, before anything already in hand; nothing for an item it
/// does not sell.
pub fn whole_price(item: ItemId) -> Option<i32> {
    sold(item).map(|def| def.cost)
}

/// The primary attribute of a seat's hero, which picks among an item's recipes of one price.
pub fn primary_of(p: &PlayerView) -> Option<Attribute> {
    hero_def(p.hero).and_then(|hero| hero.unit.primary)
}

/// The parts a buy order of `item` buys for a seat holding `held`: its cheapest recipe, the one set
/// to `primary` first among equals, without the parts held.
pub use dotaoss_core::purchase_parts as missing_for;

/// What the shop asks a seat holding `held` for one item: an item without parts costs its whole
/// price however many are held; a built one costs the parts not found in `held`, each spent
/// once, of its cheapest recipe.
pub fn price_for(item: ItemId, held: &[ItemId], primary: Option<Attribute>) -> i32 {
    parts_price(&missing_for(item, held, primary))
}

fn parts_price(parts: &[ItemId]) -> i32 {
    parts.iter().copied().filter_map(whole_price).sum()
}

/// The price after accounting for held components, followed by the whole item's price.
pub fn price_of(item: ItemId, held: &[ItemId], primary: Option<Attribute>) -> (i32, i32) {
    (
        price_for(item, held, primary),
        whole_price(item).unwrap_or(0),
    )
}

/// Starting gold left after paying for each queued purchase in order.
pub fn gold_after_queue(
    queued: impl IntoIterator<Item = ItemId>,
    primary: Option<Attribute>,
) -> i32 {
    let mut held = Vec::new();
    let mut gold = dotaoss_core::rules::STARTING_GOLD;
    for item in queued {
        gold = gold.saturating_sub(price_for(item, &held, primary));
        held.push(item);
    }
    gold
}

/// Whether a purchase fits the tactical-phase budget and the lobby's catalogue.
pub fn tactical_purchase_availability(
    catalogue: Catalogue,
    item: ItemId,
    held: &[ItemId],
    primary: Option<Attribute>,
    gold: i32,
) -> PurchaseAvailability {
    use PurchaseAvailability::*;
    if catalogue.sold(item).is_none() {
        return NotOffered;
    }
    let parts = missing_for(item, held, primary);
    if parts.is_empty() {
        NothingToBuy
    } else if parts_price(&parts) > gold {
        InsufficientGold
    } else {
        Available
    }
}

/// Remaining purchase components, stored inline without heap allocation.
#[derive(Clone, Copy)]
pub struct Parts {
    items: [ItemId; MAX_PURCHASE_TREE],
    len: usize,
}

impl Parts {
    fn from_bounded(plan: &dotaoss_core::BoundedPurchaseParts) -> Self {
        let wanted = plan.wanted();
        let mut items = [ItemId(0); MAX_PURCHASE_TREE];
        let len = wanted.len().min(items.len());
        items[..len].copy_from_slice(&wanted[..len]);
        Self { items, len }
    }

    #[must_use]
    pub fn as_slice(&self) -> &[ItemId] {
        &self.items[..self.len]
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn iter(&self) -> core::slice::Iter<'_, ItemId> {
        self.as_slice().iter()
    }
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            items: [ItemId(0); MAX_PURCHASE_TREE],
            len: 0,
        }
    }
}

impl Deref for Parts {
    type Target = [ItemId];

    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

impl AsRef<[ItemId]> for Parts {
    fn as_ref(&self) -> &[ItemId] {
        self.as_slice()
    }
}

impl PartialEq for Parts {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl Eq for Parts {}

impl PartialEq<[ItemId]> for Parts {
    fn eq(&self, other: &[ItemId]) -> bool {
        self.as_slice() == other
    }
}

impl PartialEq<&[ItemId]> for Parts {
    fn eq(&self, other: &&[ItemId]) -> bool {
        self.as_slice() == *other
    }
}

impl PartialEq<Vec<ItemId>> for Parts {
    fn eq(&self, other: &Vec<ItemId>) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl fmt::Debug for Parts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_slice(), f)
    }
}

impl<'a> IntoIterator for &'a Parts {
    type Item = &'a ItemId;
    type IntoIter = core::slice::Iter<'a, ItemId>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// The remaining purchase cost, parts, access, availability, stock, and ownership
/// for one item in a buyer's current snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quote {
    /// Gold charged on purchase (`0` when `free_purchases` is active).
    pub gold: u32,
    /// Remaining component price before `free_purchases`.
    pub recipe_gold: u32,
    /// Leaf components that buying the item still purchases, inline with zero heap allocations.
    pub parts: Parts,
    pub access: ShopAccess,
    pub availability: PurchaseAvailability,
    /// Remaining team stock for stock-limited items visible in the snapshot.
    pub stock: Option<u8>,
    /// Whether the buyer already owns this item or its consumed permanent upgrade.
    pub owned: bool,
}

/// Zero-allocation buyer context over a single snapshot and seat.
///
/// Computes the held component pool, owned items, primary attribute, shop access, and gold
/// once so quoting the entire shop catalog performs zero heap allocations.
pub struct Buyer<'s> {
    view: &'s WorldView,
    player: &'s PlayerView,
    statics: &'s MatchStatic,
    context: PurchaseContext<'s, ItemView>,
    held: [ItemId; crate::OWN_ITEM_SLOTS],
    held_len: usize,
    held_overflow: bool,
    owned: [ItemId; crate::OWN_ITEM_SLOTS + 1],
    owned_len: usize,
    owned_overflow: bool,
    primary: Option<Attribute>,
    access: ShopAccess,
    gold: Option<i32>,
    free_purchases: bool,
}

impl<'s> Buyer<'s> {
    /// Builds a buyer context for the session's own seated player on its current snapshot.
    /// Returns `None` for a spectator or before the first snapshot.
    #[must_use]
    pub fn of(session: &'s crate::ClientSession) -> Option<Self> {
        Self::for_view(session.current()?, session.slot()?, session.statics())
    }

    /// Builds a buyer context for `seat` on any snapshot `view`, supporting interpolated
    /// earlier snapshots and inspected spectator seats.
    #[must_use]
    pub fn for_view(view: &'s WorldView, seat: SlotId, statics: &'s MatchStatic) -> Option<Self> {
        let player = view.player(seat)?;
        let [hero, courier] = carriers(view, player);
        let bag = hero
            .map(|u| u.items.as_slice())
            .or_else(|| player.kit.as_ref().map(|kit| kit.items.as_slice()))
            .unwrap_or_default();
        let courier_bag = courier_items(courier, player).unwrap_or_default();
        let town_portal = hero
            .and_then(|u| u.town_portal.as_ref())
            .or_else(|| player.kit.as_ref().and_then(|kit| kit.town_portal.as_ref()));

        let mut held = [ItemId(0); crate::OWN_ITEM_SLOTS];
        let mut held_len = 0;
        let mut held_overflow = false;
        for id in purchase_pool_iter(
            player.slot,
            bag.iter()
                .chain(player.stash.iter().flatten())
                .chain(courier_bag)
                .flatten(),
        ) {
            if let Some(slot) = held.get_mut(held_len) {
                *slot = id;
                held_len += 1;
            } else {
                held_overflow = true;
                break;
            }
        }

        let mut owned = [ItemId(0); crate::OWN_ITEM_SLOTS + 1];
        let mut owned_len = 0;
        let mut owned_overflow = false;
        for stack in bag
            .iter()
            .chain(player.stash.iter().flatten())
            .chain(courier_bag)
            .flatten()
            .chain(town_portal)
        {
            if stack.owner == player.slot && stack.selling != Some(true) {
                if let Some(slot) = owned.get_mut(owned_len) {
                    *slot = stack.id;
                    owned_len += 1;
                } else {
                    owned_overflow = true;
                    break;
                }
            }
        }

        let context = purchase_context(view, player, statics);
        let access = ShopAccess {
            base: at_home_shop(&context) || context.respawning,
            secret: secret_shop_accessible(&context),
        };

        Some(Self {
            view,
            player,
            statics,
            context,
            held,
            held_len,
            held_overflow,
            owned,
            owned_len,
            owned_overflow,
            primary: primary_of(player),
            access,
            gold: player.gold,
            free_purchases: statics.metadata().rules.free_purchases,
        })
    }

    #[must_use]
    pub const fn access(&self) -> ShopAccess {
        self.access
    }

    #[must_use]
    pub const fn gold(&self) -> Option<i32> {
        self.gold
    }

    #[must_use]
    pub fn held(&self) -> &[ItemId] {
        &self.held[..self.held_len]
    }

    fn stock_left(&self, item: ItemId) -> Option<u8> {
        self.view
            .stock
            .iter()
            .find(|stock| stock.team == self.player.team && stock.item == item)
            .map(|stock| stock.left)
    }

    fn owns_item(&self, item: ItemId) -> bool {
        if !self.owned_overflow {
            return self.owned[..self.owned_len].contains(&item);
        }
        let [hero, courier] = carriers(self.view, self.player);
        let bag = hero
            .map(|u| u.items.as_slice())
            .or_else(|| self.player.kit.as_ref().map(|kit| kit.items.as_slice()))
            .unwrap_or_default();
        let courier_bag = courier_items(courier, self.player).unwrap_or_default();
        let town_portal = hero.and_then(|u| u.town_portal.as_ref()).or_else(|| {
            self.player
                .kit
                .as_ref()
                .and_then(|kit| kit.town_portal.as_ref())
        });
        bag.iter()
            .chain(self.player.stash.iter().flatten())
            .chain(courier_bag)
            .flatten()
            .chain(town_portal)
            .any(|stack| {
                stack.id == item && stack.owner == self.player.slot && stack.selling != Some(true)
            })
    }

    /// Quotes one item sold in this match with zero heap allocations.
    /// Returns `None` if `item` is not sold in the match's catalogue.
    #[must_use]
    pub fn quote(&self, item: ItemId) -> Option<Quote> {
        let catalogue = self.statics.catalogue();
        let def = catalogue.sold(item)?;
        if self.held_overflow {
            return None;
        }
        let plan = bounded_purchase_parts::<{ crate::OWN_ITEM_SLOTS }>(
            item,
            &self.held[..self.held_len],
            self.primary,
        )?;
        let parts = Parts::from_bounded(&plan);
        let recipe_cost = parts_price(parts.as_slice());
        let recipe_gold = u32::try_from(recipe_cost).unwrap_or(0);
        let gold = if self.free_purchases { 0 } else { recipe_gold };
        let affordable = self.free_purchases || self.gold.is_none_or(|g| recipe_cost <= g);
        let availability = availability_from_result(dotaoss_core::purchase_order_of_checks(
            catalogue,
            item,
            self.player.upgrades,
            parts.as_slice(),
            affordable,
            || place_parts(self.player, parts.as_slice(), &self.context),
            || purchase_stock_available(parts.as_slice(), |part| self.stock_left(part)),
        ));
        let stock = self.stock_left(item);
        let owned = self.owns_item(item) || purchase_upgrade_restricted(def, self.player.upgrades);
        Some(Quote {
            gold,
            recipe_gold,
            parts,
            access: self.access,
            availability,
            stock,
            owned,
        })
    }
}

/// A price is available only for a seat and an item sold in this match.
/// The quote does not reserve gold, stock or inventory space.
pub fn quote(session: &crate::ClientSession, item: ItemId) -> Option<Quote> {
    Buyer::of(session)?.quote(item)
}

fn availability_from_result(result: Result<(), RejectReason>) -> PurchaseAvailability {
    use PurchaseAvailability::*;
    match result {
        Ok(()) => Available,
        Err(RejectReason::UnknownItem) => NotOffered,
        Err(RejectReason::ItemRestricted) => Restricted,
        Err(RejectReason::NothingToBuy) => NothingToBuy,
        Err(RejectReason::NotEnoughGold) => InsufficientGold,
        Err(RejectReason::NotAtShop) => NoShop,
        Err(RejectReason::OutOfStock) => OutOfStock,
        Err(_) => NoPlacement,
    }
}

fn purchase_parts(view: &WorldView, player: &PlayerView, item: ItemId) -> Vec<ItemId> {
    missing_for(item, &held_items(view, player), primary_of(player))
}

pub(crate) fn purchase_cost(parts: &[ItemId], free: bool) -> i32 {
    if free { 0 } else { parts_price(parts) }
}

/// Predicts whether the buyer can receive and pay for a purchase on this snapshot.
pub fn purchase_availability(
    view: &WorldView,
    player: &PlayerView,
    statics: &MatchStatic,
    item: ItemId,
) -> PurchaseAvailability {
    purchase_availability_for_team(view, player, statics, item, Some(player.team))
}

pub(crate) fn purchase_availability_for_team(
    view: &WorldView,
    player: &PlayerView,
    statics: &MatchStatic,
    item: ItemId,
    stock_team: Option<Team>,
) -> PurchaseAvailability {
    let catalogue = statics.catalogue();
    let parts = purchase_parts(view, player, item);
    let affordable = statics.metadata().rules.free_purchases
        || player.gold.is_none_or(|gold| parts_price(&parts) <= gold);
    availability_from_result(dotaoss_core::purchase_order_of_checks(
        catalogue,
        item,
        player.upgrades,
        &parts,
        affordable,
        || place_parts(player, &parts, &purchase_context(view, player, statics)),
        || {
            purchase_stock_available(&parts, |part| {
                view.stock
                    .iter()
                    .find(|stock| Some(stock.team) == stock_team && stock.item == part)
                    .map(|stock| stock.left)
            })
        },
    ))
}

/// Whether the server finds room for what buying `item` still takes, whatever the seat can pay:
/// Base purchases reach the hero at either base or during normal respawn, then overflow
/// into the stash; secret-shop parts require a physical
/// carrier there. Mergeable charges fill a stack first. A seat whose stash is not told
/// (the other side's) has none to ask about.
pub fn purchase_fits(
    view: &WorldView,
    p: &PlayerView,
    statics: &MatchStatic,
    item: ItemId,
) -> bool {
    let parts = purchase_parts(view, p, item);
    place_parts(p, &parts, &purchase_context(view, p, statics)).is_ok()
}

pub(crate) fn place_parts(
    player: &PlayerView,
    parts: &[ItemId],
    context: &PurchaseContext<'_, ItemView>,
) -> Result<(), RejectReason> {
    if player.stash.is_none() {
        return Err(RejectReason::InventoryFull);
    }
    let mut berths = [Berth::Bag(0); dotaoss_core::MAX_PURCHASE_TREE];
    place_shop_purchase_into(player.slot, parts, context, &mut berths).map(|_| ())
}

/// A living hero can reach the stash from either base. A hero in normal respawn
/// can reach it through the kept kit.
pub fn stash_accessible(view: &WorldView, player: &PlayerView, statics: &MatchStatic) -> bool {
    if player.respawn_left > 0 {
        return player.kit.as_ref().is_some_and(|kit| !kit.reincarnating);
    }
    player
        .unit
        .and_then(|id| view.unit(id))
        .is_some_and(|hero| unit_at_home_shop(hero, statics))
}

/// Whether this living carrier physically reaches a home shop.
pub fn unit_at_home_shop(unit: &UnitView, statics: &MatchStatic) -> bool {
    purchase_carrier(unit, statics).is_some_and(|carrier| carrier.shops.base)
}

/// Whether this living carrier physically reaches a secret shop.
pub fn unit_at_secret_shop(unit: &UnitView, statics: &MatchStatic) -> bool {
    purchase_carrier(unit, statics).is_some_and(|carrier| carrier.shops.secret)
}

/// Whether a living buyer or courier physically reaches a home shop.
pub fn at_home_shop(context: &PurchaseContext<'_, ItemView>) -> bool {
    context
        .hero
        .iter()
        .chain(&context.courier)
        .any(|carrier| carrier.shops.base)
}

/// Whether a living buyer or courier physically reaches a secret shop.
pub fn at_secret_shop(context: &PurchaseContext<'_, ItemView>) -> bool {
    context
        .hero
        .iter()
        .chain(&context.courier)
        .any(|carrier| carrier.shops.secret)
}

/// Whether secret items are sold everywhere or a living carrier reaches a secret shop.
pub fn secret_shop_accessible(context: &PurchaseContext<'_, ItemView>) -> bool {
    context.universal_shop || at_secret_shop(context)
}

/// The buyer's receiving inventory, living courier and storage, with the announced shop access.
/// An untold stash has no known space, but physical access remains available to indicators.
pub fn purchase_context<'a>(
    view: &'a WorldView,
    player: &'a PlayerView,
    statics: &MatchStatic,
) -> PurchaseContext<'a, dotaoss_proto::ItemView> {
    purchase_context_on(view, player, statics, statics.metadata().universal_shop)
}

pub(crate) fn purchase_context_on<'a>(
    view: &'a WorldView,
    player: &'a PlayerView,
    geometry: &impl dotaoss_core::ShopGeometry,
    universal_shop: bool,
) -> PurchaseContext<'a, dotaoss_proto::ItemView> {
    let [hero, courier] = carriers(view, player);
    PurchaseContext {
        hero: if player.respawn_left > 0 {
            player.kit.as_ref().map(|kit| PurchaseCarrier {
                bag: Shelf {
                    slots: &kit.items,
                    town_portal: Some(&kit.town_portal),
                    combines: true,
                },
                shops: Default::default(),
            })
        } else {
            hero.and_then(|unit| purchase_carrier(unit, geometry))
        },
        courier: match courier {
            Some(unit) => purchase_carrier(unit, geometry),
            // A dead courier keeps its bag and reaches no shop, as the server holds it.
            None => player.courier_bag.as_deref().map(|slots| PurchaseCarrier {
                bag: Shelf {
                    slots,
                    town_portal: None,
                    combines: true,
                },
                shops: Default::default(),
            }),
        },
        stash: Shelf {
            slots: player.stash.as_deref().unwrap_or_default(),
            town_portal: None,
            combines: false,
        },
        universal_shop,
        respawning: player.respawn_left > 0
            && player.kit.as_ref().is_some_and(|kit| !kit.reincarnating),
        shard_waits_for_choice: shard_waits_for_choice(hero, player),
    }
}

/// Whether the hero's Shard offers numbered options, read off the abilities it shows: the hero's
/// own body while it stands, the kit its seat is told of while it lies dead.
fn shard_waits_for_choice(hero: Option<&UnitView>, player: &PlayerView) -> bool {
    let offered = |abilities: &[dotaoss_proto::AbilityView]| {
        dotaoss_core::numbered_upgrade_options_among(
            abilities
                .iter()
                .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
                .map(|ability| ability.id),
        ) > 0
    };
    match (hero, &player.kit) {
        (Some(unit), _) => offered(&unit.abilities),
        (None, Some(kit)) => offered(&kit.abilities),
        (None, None) => false,
    }
}

/// What the seat's courier carries: its unit's bag while it stands in the view, the bag its
/// seat is told of while it lies dead ([`PlayerView::courier_bag`]).
fn courier_items<'a>(
    courier: Option<&'a UnitView>,
    player: &'a PlayerView,
) -> Option<&'a [Option<dotaoss_proto::ItemView>]> {
    courier
        .map(|unit| unit.items.as_slice())
        .or(player.courier_bag.as_deref())
}

fn carriers<'a>(view: &'a WorldView, player: &PlayerView) -> [Option<&'a UnitView>; 2] {
    [
        player.unit.and_then(|id| view.unit(id)),
        view.units
            .iter()
            .find(|unit| unit.kind == UnitKind::Courier && unit.owner == Some(player.slot)),
    ]
}

pub(crate) fn purchase_carrier<'a>(
    unit: &'a UnitView,
    geometry: &impl dotaoss_core::ShopGeometry,
) -> Option<PurchaseCarrier<'a, dotaoss_proto::ItemView>> {
    if unit.hp <= 0 {
        return None;
    }
    Some(PurchaseCarrier {
        bag: Shelf {
            slots: unit.items.as_slice(),
            town_portal: (unit.kind == UnitKind::Hero).then_some(&unit.town_portal),
            combines: true,
        },
        shops: carrier_access(unit, geometry),
    })
}

pub(crate) fn carrier_access(
    unit: &UnitView,
    geometry: &impl dotaoss_core::ShopGeometry,
) -> dotaoss_core::ShopAccess {
    if unit.kind == UnitKind::Courier {
        dotaoss_core::courier_shop_access(geometry, unit.pos, unit.bound)
    } else {
        shop_access(geometry, unit.pos, unit.bound)
    }
}
