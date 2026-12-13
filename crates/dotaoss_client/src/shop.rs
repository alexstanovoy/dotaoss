//! The shop as a client reads it: what is sold, what a seat pays for an item and what it still
//! lacks to build one, and whether a purchase fits, all by dotaoss_core's rules, the ones the
//! server buys by.

#[cfg(feature = "ui")]
mod quickbuy;
#[cfg(feature = "ui")]
pub use quickbuy::{MAX_QUICK_BUY_TARGETS, QuickBuyQueue};
#[cfg(test)]
mod tests;

use dotaoss_core::{
    Berth, Catalogue, PurchaseCarrier, PurchaseContext, Shelf, hero_def, place_shop_purchase_into,
    purchase_pool, purchase_stock_available, shop_access, sold,
};
use dotaoss_proto::{
    Attribute, ItemId, ItemView, PlayerView, RejectReason, Team, UnitKind, UnitView, WorldView,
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
#[cfg(feature = "ui")]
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
#[cfg(feature = "ui")]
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

/// The remaining purchase cost and parts, with the buyer's current shop access.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    pub gold: i32,
    pub parts: Vec<ItemId>,
    pub access: dotaoss_core::ShopAccess,
}

/// A price is available only for a seat and an item sold in this match.
/// The quote does not reserve gold, stock or inventory space.
pub fn quote(session: &crate::ClientSession, item: ItemId) -> Option<Quote> {
    let view = session.current()?;
    let player = session.own_player()?;
    let statics = session.statics();
    statics.catalogue().sold(item)?;
    let parts = purchase_parts(view, player, item);
    let context = purchase_context(view, player, statics);
    Some(Quote {
        gold: purchase_cost(&parts, statics.metadata().rules.free_purchases),
        parts,
        access: dotaoss_core::ShopAccess {
            base: at_home_shop(&context) || context.respawning,
            secret: secret_shop_accessible(&context),
        },
    })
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
    use PurchaseAvailability::*;
    let catalogue = statics.catalogue();
    let parts = purchase_parts(view, player, item);
    let affordable = statics.metadata().rules.free_purchases
        || player.gold.is_none_or(|gold| parts_price(&parts) <= gold);
    match dotaoss_core::purchase_order_of_checks(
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
    ) {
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
