//! Where a purchase goes: the one rule of stacking and placing, which the server buys by and a
//! client asks before it sends a buy order.
//!
//! A stack is read through [`HeldItem`], so the server's stacks and a view's items answer the
//! same questions. A base-shop item goes to the hero at home or the stash;
//! a secret-shop item needs a physical carrier there. Mergeable charges fill a compatible stack first.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]

use dotaoss_proto::{Attribute, ItemId, RejectReason, SlotId, Ticks};

use crate::{item_def, rules, sold};

/// What the rules of stacking and placing ask of a stack, wherever it is kept.
pub trait HeldItem {
    /// Which item it is. A Ward Dispenser is its own item.
    fn id(&self) -> ItemId;
    /// Its charges; of a Ward Dispenser, its Observer Wards.
    fn charges(&self) -> u8;
    /// The Sentry Wards a Ward Dispenser holds beside its charges. Zero for any other item.
    fn sentries(&self) -> u8;
    /// The seat that bought it.
    fn owner(&self) -> SlotId;
    /// The attribute it is set to.
    fn mode(&self) -> Option<Attribute>;
    /// Whether it is marked to be sold when it next reaches the shop.
    fn for_sale(&self) -> bool;
    /// Whether it is locked against combining.
    fn locked(&self) -> bool;
}

/// How many Observer Wards and Sentry Wards a stack of the ward family holds: the two wards and
/// the Ward Dispenser they make. Nothing for any other item.
pub fn ward_counts(id: ItemId, charges: u8, sentries: u8) -> Option<(u8, u8)> {
    match id {
        ItemId::OBSERVER_WARD => Some((charges, 0)),
        ItemId::SENTRY_WARD => Some((0, charges)),
        ItemId::WARD_DISPENSER => Some((charges, sentries)),
        _ => None,
    }
}

/// Charges `incoming` may add to `held`; ownership, mode, and sale marks must match.
///
/// Of one kind that stacks, up to its cap. With `combine`, the two wards and the Ward Dispenser
/// also merge into one dispenser, whole or not at all, as far as neither count passes a byte:
/// `u8::MAX` when the whole of the source fits. A stash builds nothing, so it passes false.
pub fn merge_room(held: &impl HeldItem, incoming: &impl HeldItem, combine: bool) -> u8 {
    if held.owner() != incoming.owner()
        || held.mode() != incoming.mode()
        || held.for_sale() != incoming.for_sale()
        || held.charges() == 0
        || incoming.charges() == 0
    {
        return 0;
    }
    let limit = item_def(held.id()).map_or(0, |def| def.stack_limit);
    if held.id() == incoming.id() && limit > 0 {
        debug_assert!(held.charges() <= limit && incoming.charges() <= limit);
        return limit.saturating_sub(held.charges());
    }
    let (Some((o1, s1)), Some((o2, s2))) = (
        ward_counts(held.id(), held.charges(), held.sentries()),
        ward_counts(incoming.id(), incoming.charges(), incoming.sentries()),
    ) else {
        return 0;
    };
    let fits = o1.checked_add(o2).is_some() && s1.checked_add(s2).is_some();
    if combine && fits && !held.locked() && !incoming.locked() {
        u8::MAX
    } else {
        0
    }
}

/// One container of stacks, as far as placing a stack in it goes.
pub struct Shelf<'a, P> {
    /// The slots, in slot order.
    pub slots: &'a [Option<P>],
    /// A hero's town portal slot, numbered [`rules::TOWN_PORTAL_SLOT`]: what it holds. Absent for
    /// a container that has none (a courier's, the stash).
    pub town_portal: Option<&'a Option<P>>,
    /// Whether the wards in it come together into a Ward Dispenser: false for the stash, which
    /// builds nothing.
    pub combines: bool,
}

impl<P: HeldItem> Shelf<'_, P> {
    /// Where a whole arriving stack would go: a scroll into the town portal slot when there is
    /// one, to merge or to fill it; anything else into the first compatible stack it fits whole,
    /// then the first empty slot. The slot's number, [`rules::TOWN_PORTAL_SLOT`] for the town
    /// portal slot.
    pub fn receiving_slot(&self, incoming: &impl HeldItem) -> Option<usize> {
        if incoming.id() == ItemId::TOWN_PORTAL_SCROLL
            && let Some(held) = self.town_portal
        {
            let fits = held
                .as_ref()
                .is_none_or(|held| merge_room(held, incoming, false) >= incoming.charges());
            return fits.then_some(rules::TOWN_PORTAL_SLOT);
        }
        let merge = self.slots.iter().position(|held| {
            held.as_ref().is_some_and(|held| {
                incoming.charges() > 0
                    && merge_room(held, incoming, self.combines) >= incoming.charges()
            })
        });
        merge.or_else(|| self.slots.iter().position(Option::is_none))
    }
}

/// Where one bought part goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Berth {
    /// Nowhere: the part is consumed at once for the upgrade it grants.
    Consumed,
    /// The hero's bag, by slot number.
    Bag(usize),
    /// The stash, by slot number.
    Stash(usize),
    /// The owner's courier, which must be at the required shop.
    Courier(usize),
}

/// Which physical shops a carrier currently touches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShopAccess {
    pub base: bool,
    pub secret: bool,
}

pub struct PurchaseCarrier<'a, P> {
    pub bag: Shelf<'a, P>,
    pub shops: ShopAccess,
}

/// The buyer's persistent hero inventory, physical carriers and base-shop stash.
pub struct PurchaseContext<'a, P> {
    pub hero: Option<PurchaseCarrier<'a, P>>,
    pub courier: Option<PurchaseCarrier<'a, P>>,
    pub stash: Shelf<'a, P>,
    pub universal_shop: bool,
    /// The hero is awaiting normal respawn, rather than reincarnating.
    /// Base purchases may enter its persistent inventory without a physical shop.
    pub respawning: bool,
    /// The hero's Aghanim's Shard offers numbered options (see [`crate::numbered_upgrade_options_among`]),
    /// so a Shard bought for it waits as an item until the option is chosen instead of being
    /// consumed at once.
    pub shard_waits_for_choice: bool,
}

impl HeldItem for dotaoss_proto::ItemView {
    fn id(&self) -> ItemId {
        self.id
    }

    fn charges(&self) -> u8 {
        self.dispenser
            .map_or(self.charges.unwrap_or(0), |dispenser| dispenser.observers)
    }

    fn sentries(&self) -> u8 {
        self.dispenser.map_or(0, |dispenser| dispenser.sentries)
    }

    fn owner(&self) -> SlotId {
        self.owner
    }

    fn mode(&self) -> Option<Attribute> {
        self.mode
    }

    fn for_sale(&self) -> bool {
        self.selling() == Some(true)
    }

    fn locked(&self) -> bool {
        self.locked() == Some(true)
    }
}

/// The stack facts needed to simulate a purchase, including any parts already placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlannedStack {
    counts: Counts,
    owner: SlotId,
    mode: Option<Attribute>,
    for_sale: bool,
    locked: bool,
}

impl PlannedStack {
    /// A freshly bought stack of `def` owned by `buyer`.
    #[must_use]
    pub fn bought(buyer: SlotId, def: &crate::ItemDef) -> Self {
        Self {
            counts: Counts {
                id: def.id,
                charges: def.charges,
                sentries: 0,
            },
            owner: buyer,
            mode: def.mode,
            for_sale: false,
            locked: false,
        }
    }

    /// Snapshots the stack facts of any [`HeldItem`].
    #[must_use]
    pub fn held(item: &impl HeldItem) -> Self {
        Self {
            counts: Counts {
                id: item.id(),
                charges: item.charges(),
                sentries: item.sentries(),
            },
            owner: item.owner(),
            mode: item.mode(),
            for_sale: item.for_sale(),
            locked: item.locked(),
        }
    }

    /// Merges `incoming` into this stack if [`merge_room`] permits; returns whether it merged.
    #[must_use]
    pub fn merge_into(&mut self, incoming: Self, combines: bool) -> bool {
        let room = merge_room(self, &incoming, combines);
        if room == 0 {
            return false;
        }
        self.counts = merge_counts(self.counts, incoming.counts, room).0;
        true
    }
}

impl HeldItem for PlannedStack {
    fn id(&self) -> ItemId {
        self.counts.id
    }
    fn charges(&self) -> u8 {
        self.counts.charges
    }
    fn sentries(&self) -> u8 {
        self.counts.sentries
    }
    fn owner(&self) -> SlotId {
        self.owner
    }
    fn mode(&self) -> Option<Attribute> {
        self.mode
    }
    fn for_sale(&self) -> bool {
        self.for_sale
    }
    fn locked(&self) -> bool {
        self.locked
    }
}

const MAX_SIM_SLOTS: usize = 16;

struct SimShelf {
    slots: [Option<PlannedStack>; MAX_SIM_SLOTS],
    len: usize,
    town_portal: Option<Option<PlannedStack>>,
    combines: bool,
    is_hero_bag: bool,
}

impl SimShelf {
    fn from_shelf<P: HeldItem>(shelf: &Shelf<'_, P>, is_hero_bag: bool) -> Self {
        let mut slots = [None; MAX_SIM_SLOTS];
        let len = shelf.slots.len().min(MAX_SIM_SLOTS);
        for (dst, src) in slots[..len].iter_mut().zip(&shelf.slots[..len]) {
            *dst = src.as_ref().map(PlannedStack::held);
        }
        Self {
            slots,
            len,
            town_portal: shelf
                .town_portal
                .map(|tp| tp.as_ref().map(PlannedStack::held)),
            combines: shelf.combines,
            is_hero_bag,
        }
    }

    fn place(&mut self, buyer: SlotId, def: &crate::ItemDef) -> Option<usize> {
        let incoming = PlannedStack::bought(buyer, def);
        if def.id == ItemId::TOWN_PORTAL_SCROLL
            && let Some(tp) = &mut self.town_portal
        {
            return match tp {
                Some(held) if merge_room(held, &incoming, false) >= incoming.charges() => {
                    let room = merge_room(held, &incoming, false);
                    held.counts = merge_counts(held.counts, incoming.counts, room).0;
                    Some(rules::TOWN_PORTAL_SLOT)
                }
                None => {
                    *tp = Some(incoming);
                    Some(rules::TOWN_PORTAL_SLOT)
                }
                _ => None,
            };
        }
        let mut empty = None;
        for at in 0..self.len {
            if self.is_hero_bag && !def.limits.backpack && at >= rules::INVENTORY_SLOTS {
                continue;
            }
            match &mut self.slots[at] {
                Some(held)
                    if def.stack_limit > 0
                        && incoming.charges() > 0
                        && merge_room(held, &incoming, self.combines) >= incoming.charges() =>
                {
                    let room = merge_room(held, &incoming, self.combines);
                    held.counts = merge_counts(held.counts, incoming.counts, room).0;
                    return Some(at);
                }
                None if empty.is_none() => empty = Some(at),
                _ => {}
            }
        }
        if let Some(at) = empty {
            self.slots[at] = Some(incoming);
        }
        empty
    }
}

/// Simulates auto-combining `incoming` into up to two full shelves belonging to `buyer`
/// without heap allocation. Returns `(shelf_idx, landing_slot)` when a recipe completes.
fn auto_combine_with_incoming(
    buyer: SlotId,
    shelves: &mut [&mut [Option<PlannedStack>]],
    first_is_hero_bag: bool,
    incoming: ItemId,
) -> Option<(usize, usize)> {
    let mut entries = [(0u8, 0u8, ItemId(0), 0u8); MAX_SIM_SLOTS * 2];
    let mut n = 0;
    for (si, shelf) in shelves.iter().enumerate() {
        for (slot, stack) in shelf.iter().enumerate() {
            if let Some(s) = stack
                && s.owner == buyer
                && !s.for_sale
                && !s.locked
            {
                entries[n] = (si as u8, slot as u8, s.counts.id, s.counts.charges);
                n += 1;
            }
        }
    }
    for def in crate::ITEMS.iter().filter(|d| !d.retired) {
        for recipe in def.recipes() {
            if recipe.parts.len() > crate::MAX_COMPONENTS || !recipe.parts.contains(&incoming) {
                continue;
            }
            let (mut used, mut used_inc, mut matched) = ([0u8; MAX_SIM_SLOTS * 2], false, true);
            for &part in recipe.parts {
                if !used_inc && part == incoming {
                    used_inc = true;
                    continue;
                }
                let found = entries[..n].iter().enumerate().position(|(i, e)| {
                    e.2 == part && (if recipe.by_charges { e.3 } else { 1 }) > used[i]
                });
                if let Some(i) = found {
                    used[i] += 1;
                } else {
                    matched = false;
                    break;
                }
            }
            if !matched {
                continue;
            }
            let assembled_upgrade = def
                .permanent
                .is_some_and(|g| g.on == crate::UpgradeOn::Assemble);
            let landing = entries[..n]
                .iter()
                .enumerate()
                .find_map(|(i, &(si, slot, id, ch))| {
                    if used[i] == 0 {
                        return None;
                    }
                    let vacated = if recipe.by_charges {
                        ch <= used[i]
                    } else {
                        !crate::item_def(id).is_some_and(|p| p.stack_limit > 0) || ch <= 1
                    };
                    let ok = assembled_upgrade
                        || (vacated
                            && (def.limits.backpack
                                || !(first_is_hero_bag
                                    && si == 0
                                    && usize::from(slot) >= rules::INVENTORY_SLOTS)));
                    ok.then_some((usize::from(si), usize::from(slot)))
                });
            let Some((land_si, land_slot)) = landing else {
                continue;
            };
            for (i, &(si, slot, id, _)) in entries[..n].iter().enumerate() {
                if used[i] == 0 {
                    continue;
                }
                let cell = &mut shelves[usize::from(si)][usize::from(slot)];
                if let Some(s) = cell {
                    let dec = if recipe.by_charges {
                        used[i]
                    } else if crate::item_def(id).is_some_and(|p| p.stack_limit > 0)
                        && s.counts.charges > 1
                    {
                        1
                    } else {
                        s.counts.charges
                    };
                    s.counts.charges = s.counts.charges.saturating_sub(dec);
                    if s.counts.charges == 0 {
                        *cell = None;
                    }
                }
            }
            if !assembled_upgrade {
                shelves[land_si][land_slot] = Some(PlannedStack::bought(buyer, def));
            }
            return Some((land_si, land_slot));
        }
    }
    None
}

/// Whether delivering/buying `incoming` into a full container owned by `buyer` auto-combines
/// with unlocked, non-for-sale components (reused by `M09B` courier delivery `COUR-04`).
pub fn can_auto_combine_into_full_pool<P: HeldItem>(
    buyer: SlotId,
    slots: &[Option<P>],
    is_hero_bag: bool,
    incoming: ItemId,
) -> bool {
    let mut sim = [None; MAX_SIM_SLOTS];
    let len = slots.len().min(MAX_SIM_SLOTS);
    for (dst, src) in sim[..len].iter_mut().zip(&slots[..len]) {
        *dst = src.as_ref().map(PlannedStack::held);
    }
    let slice: &mut [Option<PlannedStack>] = &mut sim[..len];
    auto_combine_with_incoming(buyer, &mut [slice], is_hero_bag, incoming).is_some()
}

fn combine_one(
    buyer: SlotId,
    shelf: &mut SimShelf,
    part: ItemId,
    mk: fn(usize) -> Berth,
) -> Option<Berth> {
    let len = shelf.len;
    auto_combine_with_incoming(
        buyer,
        &mut [&mut shelf.slots[..len]],
        shelf.is_hero_bag,
        part,
    )
    .map(|(_, slot)| mk(slot))
}

fn combine_pair(
    buyer: SlotId,
    hero: &mut SimShelf,
    stash: &mut SimShelf,
    part: ItemId,
) -> Option<Berth> {
    let (hlen, slen) = (hero.len, stash.len);
    auto_combine_with_incoming(
        buyer,
        &mut [&mut hero.slots[..hlen], &mut stash.slots[..slen]],
        true,
        part,
    )
    .map(|(si, slot)| {
        if si == 0 {
            Berth::Bag(slot)
        } else {
            Berth::Stash(slot)
        }
    })
}

/// Resolve every missing part before charging gold or moving any item. Base-shop
/// purchases may wait in the stash; secret-shop purchases need a physical carrier.
pub fn place_shop_purchase<P: HeldItem>(
    buyer: SlotId,
    parts: &[ItemId],
    context: &PurchaseContext<'_, P>,
) -> Result<Vec<Berth>, RejectReason> {
    let mut berths = vec![Berth::Bag(0); parts.len()];
    let count = place_shop_purchase_into(buyer, parts, context, &mut berths)?;
    berths.truncate(count);
    Ok(berths)
}

/// The allocation-free form of [`place_shop_purchase`]. The output must hold every part.
pub fn place_shop_purchase_into<P: HeldItem>(
    buyer: SlotId,
    parts: &[ItemId],
    context: &PurchaseContext<'_, P>,
    output: &mut [Berth],
) -> Result<usize, RejectReason> {
    if parts.is_empty() {
        return Err(RejectReason::NothingToBuy);
    }
    if output.len() < parts.len() {
        return Err(RejectReason::InventoryFull);
    }
    let mut hero = context
        .hero
        .as_ref()
        .map(|c| SimShelf::from_shelf(&c.bag, true));
    let mut courier = context
        .courier
        .as_ref()
        .map(|c| SimShelf::from_shelf(&c.bag, false));
    let mut stash = SimShelf::from_shelf(&context.stash, false);
    let hero_base = context
        .hero
        .as_ref()
        .is_some_and(|c| c.shops.base || context.respawning);
    let courier_base = context.courier.as_ref().is_some_and(|c| c.shops.base);
    let hero_secret = context.hero.as_ref().is_some_and(|c| c.shops.secret);
    let courier_secret = context.courier.as_ref().is_some_and(|c| c.shops.secret);

    for (count, &part) in parts.iter().enumerate() {
        let item = sold(part).ok_or(RejectReason::UnknownItem)?;
        let on_purchase = item
            .permanent
            .filter(|grant| grant.on == crate::UpgradeOn::Purchase)
            .map(|grant| grant.upgrade);
        let waits_for_choice =
            on_purchase == Some(crate::HeroUpgrade::Shard) && context.shard_waits_for_choice;
        let berth = if waits_for_choice {
            // Anywhere, not by the shops: the Shard needs no carrier, only the hero's own bag.
            context.hero.as_ref().ok_or(RejectReason::HeroDead)?;
            hero.as_mut()
                .and_then(|shelf| shelf.place(buyer, item).map(Berth::Bag))
        } else if on_purchase.is_some() {
            context.hero.as_ref().ok_or(RejectReason::HeroDead)?;
            Some(Berth::Consumed)
        } else if item.secret_shop && !context.universal_shop {
            if !hero_secret && !courier_secret {
                return Err(RejectReason::NotAtShop);
            }
            hero.as_mut()
                .filter(|_| hero_secret)
                .and_then(|s| s.place(buyer, item).map(Berth::Bag))
                .or_else(|| {
                    courier
                        .as_mut()
                        .filter(|_| courier_secret)
                        .and_then(|s| s.place(buyer, item).map(Berth::Courier))
                })
                .or_else(|| {
                    hero.as_mut().filter(|_| hero_secret).and_then(|h| {
                        if hero_base {
                            combine_pair(buyer, h, &mut stash, part)
                        } else {
                            combine_one(buyer, h, part, Berth::Bag)
                        }
                    })
                })
                .or_else(|| {
                    courier
                        .as_mut()
                        .filter(|_| courier_secret)
                        .and_then(|c| combine_one(buyer, c, part, Berth::Courier))
                })
        } else {
            hero.as_mut()
                .filter(|_| hero_base)
                .and_then(|s| s.place(buyer, item).map(Berth::Bag))
                .or_else(|| stash.place(buyer, item).map(Berth::Stash))
                .or_else(|| match hero.as_mut().filter(|_| hero_base) {
                    Some(h) => combine_pair(buyer, h, &mut stash, part),
                    None => combine_one(buyer, &mut stash, part, Berth::Stash),
                })
                .or_else(|| {
                    courier
                        .as_mut()
                        .filter(|_| courier_base)
                        .and_then(|s| s.place(buyer, item).map(Berth::Courier))
                })
                .or_else(|| {
                    courier
                        .as_mut()
                        .filter(|_| courier_base)
                        .and_then(|c| combine_one(buyer, c, part, Berth::Courier))
                })
        }
        .ok_or(RejectReason::InventoryFull)?;
        output[count] = berth;
    }
    Ok(parts.len())
}

/// A stack's counts: what the rules of stacking move between two stacks. A Ward Dispenser's
/// Observer Wards are its `charges`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub id: ItemId,
    pub charges: u8,
    /// The Sentry Wards a Ward Dispenser holds beside its charges. Zero for any other item.
    pub sentries: u8,
}

/// What two stacks become when `incoming` merges into `held` by [`merge_room`]'s leave: the
/// counts of `held` and of what is left of `incoming` (none, for a ward, which goes in whole). The
/// one arithmetic of stacking, which the server's stacks and a client's picture of a bag share.
/// `room` is [`merge_room`] of the two, and is not zero.
pub fn merge_counts(held: Counts, incoming: Counts, room: u8) -> (Counts, Counts) {
    if held.id == incoming.id && item_def(held.id).is_some_and(|def| def.stack_limit > 0) {
        let moved = room.min(incoming.charges);
        return (
            Counts {
                charges: held.charges + moved,
                ..held
            },
            Counts {
                charges: incoming.charges - moved,
                ..incoming
            },
        );
    }
    let (o1, s1) = ward_counts(held.id, held.charges, held.sentries).unwrap_or_default();
    let (o2, s2) =
        ward_counts(incoming.id, incoming.charges, incoming.sentries).unwrap_or_default();
    (
        Counts {
            id: ItemId::WARD_DISPENSER,
            charges: o1 + o2,
            sentries: s1 + s2,
        },
        Counts {
            charges: 0,
            sentries: 0,
            ..incoming
        },
    )
}

impl HeldItem for (Counts, SlotId, Option<Attribute>) {
    fn id(&self) -> ItemId {
        self.0.id
    }
    fn charges(&self) -> u8 {
        self.0.charges
    }
    fn sentries(&self) -> u8 {
        self.0.sentries
    }
    fn owner(&self) -> SlotId {
        self.1
    }
    fn mode(&self) -> Option<Attribute> {
        self.2
    }
    fn for_sale(&self) -> bool {
        false
    }
    fn locked(&self) -> bool {
        false
    }
}

/// The bag a seat will hold when the match has bought `queue` for it one by one, as the strategy
/// phase shows it: every item bought whole by the same rule of stacking and placing the server
/// buys by (a consumable or ward joins a compatible stack with room, the two wards make a Ward
/// Dispenser, anything else takes the first empty slot). Items past the `slots` of the bag are
/// not shown; the match puts them in the stash.
pub fn queued_bag(buyer: SlotId, queue: &[ItemId], slots: usize) -> Vec<Option<Counts>> {
    let mut bag: Vec<Option<(Counts, SlotId, Option<Attribute>)>> = vec![None; slots];
    for &item in queue {
        let Some(def) = sold(item) else {
            continue;
        };
        let bought = (
            Counts {
                id: item,
                charges: def.charges,
                sentries: 0,
            },
            buyer,
            def.mode,
        );
        let shelf = Shelf {
            slots: &bag,
            town_portal: None,
            combines: true,
        };
        let Some(at) = shelf.receiving_slot(&bought) else {
            continue;
        };
        match bag[at] {
            Some(held) => {
                let room = merge_room(&held, &bought, true);
                bag[at] = Some((merge_counts(held.0, bought.0, room).0, held.1, held.2));
            }
            None => bag[at] = Some(bought),
        }
    }
    bag.into_iter()
        .map(|slot| slot.map(|(counts, ..)| counts))
        .collect()
}

/// Number of own hero, stash, and courier item slots.
pub const OWN_ITEM_SLOTS: usize = dotaoss_proto::limits::HERO_ITEM_SLOTS
    + rules::STASH_SLOTS
    + dotaoss_proto::limits::COURIER_ITEM_SLOTS;

/// The primary attribute of a seat's hero, which picks among an item's recipes of one price.
#[must_use]
pub fn view_primary_of(player: &dotaoss_proto::PlayerView) -> Option<Attribute> {
    crate::hero_def(player.hero).and_then(|hero| hero.unit.primary)
}

/// Whole-item price sum for a slice of purchase parts.
#[must_use]
pub fn parts_price(parts: &[ItemId]) -> i32 {
    parts
        .iter()
        .copied()
        .filter_map(|id| sold(id).map(|def| def.cost))
        .sum()
}

/// Gold cost charged for `parts` under `free_purchases`.
#[must_use]
pub fn purchase_cost(parts: &[ItemId], free_purchases: bool) -> i32 {
    if free_purchases {
        0
    } else {
        parts_price(parts)
    }
}

/// The hero and courier units of `player` currently present in `view`.
#[must_use]
pub fn view_carriers<'a>(
    view: &'a dotaoss_proto::WorldView,
    player: &dotaoss_proto::PlayerView,
) -> [Option<&'a dotaoss_proto::UnitView>; 2] {
    [
        player.unit.and_then(|id| view.unit(id)),
        view.units.iter().find(|unit| {
            unit.kind == dotaoss_proto::UnitKind::Courier && unit.owner == Some(player.slot)
        }),
    ]
}

/// What the seat's courier carries: its unit's bag while it stands in the view, or the bag its
/// seat is told of while it lies dead (`PlayerView::courier_bag`).
#[must_use]
pub fn view_courier_items<'a>(
    courier: Option<&'a dotaoss_proto::UnitView>,
    player: &'a dotaoss_proto::PlayerView,
) -> Option<&'a [Option<dotaoss_proto::ItemView>]> {
    courier
        .map(|unit| unit.items.as_slice())
        .or(player.courier_bag())
}

/// Iterates all item stacks in `player`'s hero bag (or fallen kit while dead), stash, and courier
/// bag, plus the hero's town-portal slot when `include_town_portal` is true.
pub fn view_own_stacks<'a>(
    view: &'a dotaoss_proto::WorldView,
    player: &'a dotaoss_proto::PlayerView,
    include_town_portal: bool,
) -> impl Iterator<Item = &'a dotaoss_proto::ItemView> {
    let [hero, courier] = view_carriers(view, player);
    let bag = hero
        .map(|unit| unit.items.as_slice())
        .or_else(|| player.kit().map(|kit| kit.items.as_slice()))
        .unwrap_or_default();
    let courier_bag = view_courier_items(courier, player).unwrap_or_default();
    let town_portal = include_town_portal
        .then(|| {
            hero.and_then(|unit| unit.town_portal.as_ref())
                .or_else(|| player.kit().and_then(|kit| kit.town_portal.as_ref()))
        })
        .flatten();
    bag.iter()
        .chain(player.stash().into_iter().flatten())
        .chain(courier_bag)
        .flatten()
        .chain(town_portal)
}

/// Consumed permanent upgrades of `player`, counting an unmuted Aghanim's Shard waiting in the
/// hero's live inventory (or fallen kit while dead) for its upgrade choice.
#[must_use]
pub fn view_effective_upgrades(
    view: &dotaoss_proto::WorldView,
    player: &dotaoss_proto::PlayerView,
) -> Option<dotaoss_proto::HeroUpgrades> {
    let waiting_shard = match (player.kit(), player.unit.and_then(|id| view.unit(id))) {
        (Some(kit), _) => kit
            .items
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .any(|item| item.id == crate::SHARD_ITEM && item.mute_left() == Ticks::ZERO),
        (None, Some(unit)) => crate::admission::carries_shard(unit),
        (None, None) => false,
    };
    player
        .upgrades()
        .map(|upgrades| dotaoss_proto::HeroUpgrades {
            shard: upgrades.shard || waiting_shard,
            ..upgrades
        })
}

/// Physical shop access of a living unit against `geometry`.
#[must_use]
pub fn view_carrier_access(
    unit: &dotaoss_proto::UnitView,
    geometry: &impl crate::ShopGeometry,
) -> ShopAccess {
    if unit.kind == dotaoss_proto::UnitKind::Courier {
        crate::courier_shop_access(geometry, unit.pos, unit.bound)
    } else {
        crate::shop_access(geometry, unit.pos, unit.bound)
    }
}

/// Living carrier bag and physical shop access for purchase placement.
#[must_use]
pub fn view_purchase_carrier<'a>(
    unit: &'a dotaoss_proto::UnitView,
    geometry: &impl crate::ShopGeometry,
) -> Option<PurchaseCarrier<'a, dotaoss_proto::ItemView>> {
    if unit.hp <= 0 {
        return None;
    }
    Some(PurchaseCarrier {
        bag: Shelf {
            slots: unit.items.as_slice(),
            town_portal: (unit.kind == dotaoss_proto::UnitKind::Hero).then_some(&unit.town_portal),
            combines: true,
        },
        shops: view_carrier_access(unit, geometry),
    })
}

fn shard_waits_for_choice(
    hero: Option<&dotaoss_proto::UnitView>,
    player: &dotaoss_proto::PlayerView,
) -> bool {
    let offered = |abilities: &[dotaoss_proto::AbilityView]| {
        crate::numbered_upgrade_options_among(
            abilities
                .iter()
                .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
                .map(|ability| ability.id),
        ) > 0
    };
    match (hero, player.kit()) {
        (Some(unit), _) => offered(&unit.abilities),
        (None, Some(kit)) => offered(&kit.abilities),
        (None, None) => false,
    }
}

/// Builds a [`PurchaseContext`] from a snapshot `view`, `player` row, and `geometry`.
#[must_use]
pub fn view_purchase_context<'a>(
    view: &'a dotaoss_proto::WorldView,
    player: &'a dotaoss_proto::PlayerView,
    geometry: &impl crate::ShopGeometry,
    universal_shop: bool,
) -> PurchaseContext<'a, dotaoss_proto::ItemView> {
    let [hero, courier] = view_carriers(view, player);
    PurchaseContext {
        hero: if player.respawn_left > Ticks::ZERO {
            player.kit().map(|kit| PurchaseCarrier {
                bag: Shelf {
                    slots: &kit.items,
                    town_portal: Some(&kit.town_portal),
                    combines: true,
                },
                shops: ShopAccess::default(),
            })
        } else {
            hero.and_then(|unit| view_purchase_carrier(unit, geometry))
        },
        courier: match courier {
            Some(unit) => view_purchase_carrier(unit, geometry),
            None => player.courier_bag().map(|slots| PurchaseCarrier {
                bag: Shelf {
                    slots,
                    town_portal: None,
                    combines: true,
                },
                shops: ShopAccess::default(),
            }),
        },
        stash: Shelf {
            slots: player.stash().unwrap_or_default(),
            town_portal: None,
            combines: false,
        },
        universal_shop,
        respawning: player.respawn_left > Ticks::ZERO
            && player.kit().is_some_and(|kit| !kit.reincarnating),
        shard_waits_for_choice: shard_waits_for_choice(hero, player),
    }
}

/// Places `parts` for `player` against `context` using inline stack storage (zero allocations).
pub fn view_place_parts(
    player: &dotaoss_proto::PlayerView,
    parts: &[ItemId],
    context: &PurchaseContext<'_, dotaoss_proto::ItemView>,
) -> Result<(), RejectReason> {
    if player.stash().is_none() {
        return Err(RejectReason::InventoryFull);
    }
    let mut berths = [Berth::Bag(0); crate::MAX_PURCHASE_TREE];
    place_shop_purchase_into(player.slot, parts, context, &mut berths).map(|_| ())
}
