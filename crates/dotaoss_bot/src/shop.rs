//! Bounded reservations for purchases issued before the next received snapshot.

use crate::memory::{Player, Snapshot};
use dotaoss_core::{Berth, Counts, HeldItem, PurchaseCarrier, PurchaseContext, Shelf, ShopAccess};
use dotaoss_proto::{
    Attribute, ItemId, ItemView, RejectReason, SlotId, StockView, Team, UnitKind, UnitView,
};

#[derive(Clone, Copy)]
struct StoredItem {
    counts: Counts,
    owner: SlotId,
    mode: Option<Attribute>,
    selling: bool,
    locked: bool,
}

impl StoredItem {
    fn observed(item: &ItemView) -> Self {
        Self {
            counts: Counts {
                id: item.id,
                charges: item
                    .dispenser
                    .map_or(item.charges.unwrap_or(0), |counts| counts.observers),
                sentries: item.dispenser.map_or(0, |counts| counts.sentries),
            },
            owner: item.owner,
            mode: item.mode,
            selling: item.selling == Some(true),
            locked: item.locked == Some(true),
        }
    }
    fn bought(id: ItemId, owner: SlotId) -> Option<Self> {
        let item = dotaoss_core::item_def(id)?;
        Some(Self {
            counts: Counts {
                id,
                charges: item.charges,
                sentries: 0,
            },
            owner,
            mode: item.mode,
            selling: false,
            locked: false,
        })
    }
}

impl HeldItem for StoredItem {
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
        self.selling
    }
    fn locked(&self) -> bool {
        self.locked
    }
}

#[derive(Clone)]
struct Bag {
    slots: Vec<Option<StoredItem>>,
    portal: Option<StoredItem>,
}

impl Bag {
    fn observed(slots: &[Option<ItemView>], portal: Option<&ItemView>) -> Self {
        Self {
            slots: slots
                .iter()
                .map(|item| item.as_ref().map(StoredItem::observed))
                .collect(),
            portal: portal.map(StoredItem::observed),
        }
    }
    fn shelf(&self, portal: bool, combines: bool) -> Shelf<'_, StoredItem> {
        Shelf {
            slots: &self.slots,
            town_portal: portal.then_some(&self.portal),
            combines,
        }
    }
    fn put(&mut self, slot: usize, incoming: StoredItem, combines: bool) -> Option<()> {
        let held = if slot == dotaoss_core::rules::TOWN_PORTAL_SLOT {
            &mut self.portal
        } else {
            self.slots.get_mut(slot)?
        };
        if let Some(previous) = held {
            let room = dotaoss_core::merge_room(previous, &incoming, combines);
            if room == 0 {
                return None;
            }
            previous.counts = dotaoss_core::merge_counts(previous.counts, incoming.counts, room).0;
        } else {
            *held = Some(incoming);
        }
        Some(())
    }
}

#[derive(Clone)]
struct Inventory {
    slot: SlotId,
    gold: i32,
    primary: Option<Attribute>,
    respawning: bool,
    /// The hero's Shard offers numbered options, so one bought waits in its bag for the choice.
    shard_waits_for_choice: bool,
    bag: Bag,
    stash: Bag,
    courier: Bag,
    hero_shop: Option<ShopAccess>,
    courier_shop: Option<ShopAccess>,
}

impl Inventory {
    fn observed(snapshot: &Snapshot, player: &Player) -> Option<Self> {
        let unit = player.unit?;
        let hero = snapshot.known_unit(unit);
        let courier = snapshot.units.iter().find(|known| {
            known.unit.kind == UnitKind::Courier && known.unit.owner == Some(player.slot)
        });
        let bag = player
            .kit
            .as_ref()
            .map(|kit| kit.items.as_slice())
            .or_else(|| hero.map(|known| known.unit.items.as_slice()))
            .unwrap_or_default();
        let portal = player
            .kit
            .as_ref()
            .map(|kit| &kit.town_portal)
            .or_else(|| hero.map(|known| &known.unit.town_portal))
            .and_then(Option::as_ref);
        let abilities = player
            .kit
            .as_ref()
            .map(|kit| kit.abilities.as_slice())
            .or_else(|| hero.map(|known| known.unit.abilities.as_slice()))
            .unwrap_or_default();
        let shard_waits_for_choice = dotaoss_core::numbered_upgrade_options_among(
            abilities
                .iter()
                .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
                .map(|ability| ability.id),
        ) > 0;
        Some(Self {
            slot: player.slot,
            gold: player.gold?,
            primary: dotaoss_core::hero_def(player.hero).and_then(|hero| hero.unit.primary),
            respawning: player.respawn_left > 0
                && player.kit.as_ref().is_some_and(|kit| !kit.reincarnating),
            shard_waits_for_choice,
            bag: Bag::observed(bag, portal),
            stash: Bag::observed(player.stash.as_deref()?, None),
            courier: Bag::observed(
                courier.map_or(&[], |known| known.unit.items.as_slice()),
                None,
            ),
            hero_shop: hero
                .filter(|known| known.visible && known.unit.hp > 0 && player.respawn_left == 0)
                .map(|known| carrier(snapshot.map, &snapshot.rules(), &known.unit).shops),
            courier_shop: courier
                .filter(|known| known.visible && known.unit.hp > 0)
                .map(|known| carrier(snapshot.map, &snapshot.rules(), &known.unit).shops),
        })
    }

    /// What `buyer` can reach: a purchase is placed by the shops that unit touches and into its own bag, never
    /// by the other unit's, though the world lets either of the seat's units pay.
    fn context(&self, universal_shop: bool, buyer: Buyer) -> PurchaseContext<'_, StoredItem> {
        let hero = self
            .hero_shop
            .or(self.respawning.then_some(ShopAccess::default()))
            .map(|shops| PurchaseCarrier {
                bag: self.bag.shelf(true, true),
                shops,
            });
        let courier = self.courier_shop.map(|shops| PurchaseCarrier {
            bag: self.courier.shelf(false, true),
            shops,
        });
        PurchaseContext {
            hero: hero.filter(|_| buyer == Buyer::Hero),
            courier: courier.filter(|_| buyer == Buyer::Courier),
            stash: self.stash.shelf(false, false),
            universal_shop,
            respawning: self.respawning,
            shard_waits_for_choice: self.shard_waits_for_choice,
        }
    }

    fn plan(
        &self,
        snapshot: &Snapshot,
        item: ItemId,
        buyer: Buyer,
    ) -> Result<PurchasePlan, Purchase> {
        let held = dotaoss_core::purchase_pool(
            self.slot,
            self.bag
                .slots
                .iter()
                .chain(&self.stash.slots)
                .chain(&self.courier.slots)
                .flatten(),
        );
        let parts = dotaoss_core::purchase_parts(item, &held, self.primary);
        let mut cost = 0i32;
        for &part in &parts {
            cost = cost.saturating_add(
                snapshot
                    .catalogue
                    .sold(part)
                    .ok_or(Purchase::Disallowed)?
                    .cost,
            );
        }
        let placed = dotaoss_core::place_shop_purchase(
            self.slot,
            &parts,
            &self.context(snapshot.rules().universal_shop, buyer),
        );
        if snapshot.rules().free_purchases {
            cost = 0;
        }
        let berths = match placed {
            // Dota answers a short purse before it looks for the shop.
            Err(RejectReason::NotAtShop) if cost > self.gold => {
                return Err(Purchase::InsufficientGold);
            }
            Err(RejectReason::NotAtShop) => return Err(Purchase::NotAtSecretShop),
            Err(RejectReason::InventoryFull) => return Err(Purchase::OutOfStock),
            Err(_) => return Err(Purchase::Disallowed),
            Ok(berths) => berths,
        };
        if cost > self.gold {
            return Err(Purchase::InsufficientGold);
        }
        Ok(PurchasePlan {
            parts,
            berths,
            cost,
        })
    }

    fn apply(&mut self, plan: PurchasePlan) -> Option<()> {
        for (part, berth) in plan.parts.into_iter().zip(plan.berths) {
            let item = StoredItem::bought(part, self.slot)?;
            match berth {
                Berth::Consumed => (),
                Berth::Bag(slot) => self.bag.put(slot, item, true)?,
                Berth::Stash(slot) => self.stash.put(slot, item, false)?,
                Berth::Courier(slot) => self.courier.put(slot, item, true)?,
            }
        }
        // Assembly runs at upkeep after ordered purchases, so retain the parts for this turn.
        self.gold -= plan.cost;
        Some(())
    }
}

struct PurchasePlan {
    parts: Vec<ItemId>,
    berths: Vec<Berth>,
    cost: i32,
}

#[derive(Clone)]
pub struct Plan {
    inventories: Vec<Inventory>,
    stock: Vec<StockView>,
    team: Team,
}

impl crate::stock::Seat<'_> {
    /// Reserve gold, stock and inventory space only after the command has been staged.
    pub fn buy(
        &mut self,
        purchases: &mut Option<Plan>,
        unit: dotaoss_proto::EntityId,
        item: ItemId,
        buyer: Buyer,
    ) -> Result<Purchase, &'static str> {
        use dotaoss_client::IssuedOrder;
        use dotaoss_proto::Order;
        let slot = self.current_slot.ok_or("action requires the active bot")?;
        let snapshot = self.snapshot.ok_or("a current view is required")?;
        let bag = purchases.get_or_insert_with(|| Plan::observed(snapshot));
        let plan = match bag.plan_buy(snapshot, slot, item, buyer) {
            Ok(plan) => plan,
            Err(code) => return Ok(code),
        };
        let order = match buyer {
            Buyer::Courier => IssuedOrder::courier(unit, Order::Buy { item }),
            Buyer::Hero | Buyer::DeadCourier => IssuedOrder::hero(Order::Buy { item }),
        };
        self.issue(order)?;
        Ok(bag.commit_buy(slot, plan))
    }
}

impl Plan {
    pub fn observed(snapshot: &Snapshot) -> Self {
        Self {
            inventories: snapshot
                .players
                .iter()
                .filter(|player| player.team == snapshot.team)
                .filter_map(|player| Inventory::observed(snapshot, player))
                .collect(),
            stock: snapshot.stock.clone(),
            team: snapshot.team,
        }
    }

    pub fn gold(&self, slot: SlotId) -> Option<i32> {
        self.inventories
            .iter()
            .find(|inventory| inventory.slot == slot)
            .map(|inventory| inventory.gold)
    }

    /// Validates a purchase by `buyer` without cloning the team projection or mutating any state.
    fn plan_buy(
        &self,
        snapshot: &Snapshot,
        slot: SlotId,
        item: ItemId,
        buyer: Buyer,
    ) -> Result<PurchasePlan, Purchase> {
        if snapshot.catalogue.sold(item).is_none() {
            return Err(Purchase::Disallowed);
        }
        let Some(inventory) = self
            .inventories
            .iter()
            .find(|inventory| inventory.slot == slot)
        else {
            return Err(Purchase::Disallowed);
        };
        let plan = inventory.plan(snapshot, item, buyer)?;
        let team = self.team;
        let shelf = |stock: &StockView, part: ItemId| stock.team == team && stock.item == part;
        // Each bought component takes one from its own shelf, as the world sells them.
        let left = |part| {
            self.stock
                .iter()
                .find(|stock| shelf(stock, part))
                .map(|stock| stock.left)
        };
        if !dotaoss_core::purchase_stock_available(&plan.parts, left) {
            return Err(Purchase::OutOfStock);
        }
        Ok(plan)
    }

    /// Applies an already-validated plan in place for `slot` and decrements team stock.
    fn commit_buy(&mut self, slot: SlotId, plan: PurchasePlan) -> Purchase {
        let Some(inventory) = self
            .inventories
            .iter_mut()
            .find(|inventory| inventory.slot == slot)
        else {
            return Purchase::Disallowed;
        };
        let parts = plan.parts.clone();
        let mut staged = inventory.clone();
        if staged.apply(plan).is_none() {
            return Purchase::Disallowed;
        }
        *inventory = staged;
        let team = self.team;
        let shelf = |stock: &StockView, part: ItemId| stock.team == team && stock.item == part;
        for part in parts {
            if let Some(stock) = self.stock.iter_mut().find(|stock| shelf(stock, part)) {
                stock.left -= 1;
            }
        }
        Purchase::Success
    }
}

const _: () = assert!(
    4 * (10 * (std::mem::size_of::<Inventory>() + 22 * std::mem::size_of::<StoredItem>())
        + dotaoss_proto::limits::MAX_VIEW_STOCK * std::mem::size_of::<StockView>())
        < 1 << 20
);

/// The unit a script buys through: the shops it touches and the bag it carries decide the purchase.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Buyer {
    Hero,
    Courier,
    DeadCourier,
}

/// Purchase result codes from Dota's bot API.
#[derive(Clone, Copy)]
#[repr(i16)]
pub enum Purchase {
    Success = -1,
    OutOfStock = 82,
    Disallowed = 78,
    ForeignCourier = 68,
    InsufficientGold = 63,
    NotAtSecretShop = 62,
    InvalidName = 33,
}

/// What a unit may buy from where it stands, by the world's shop rules: a hero at either base
/// shop or a secret shop, a courier within its authored home-shop trigger or a secret shop.
pub fn carrier<'a>(
    map: &dotaoss_core::MapDef,
    rules: &dotaoss_proto::MatchRules,
    unit: &'a UnitView,
) -> PurchaseCarrier<'a, dotaoss_proto::ItemView> {
    let shop = dotaoss_core::MapShop::new(map, rules);
    PurchaseCarrier {
        bag: Shelf {
            slots: &unit.items,
            town_portal: (unit.kind == UnitKind::Hero).then_some(&unit.town_portal),
            combines: true,
        },
        shops: if unit.kind == UnitKind::Courier {
            dotaoss_core::courier_shop_access(&shop, unit.pos, unit.bound)
        } else {
            dotaoss_core::shop_access(&shop, unit.pos, unit.bound)
        },
    }
}
