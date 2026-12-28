//! Bounds used by simulation order processing, state and per-side visibility.
//! Wire-only framing, decoding and chat limits remain in `limits`.

use crate::{GameSpan, TickRate};

// The wire digest includes these tick counts. The game rules keep the exact spans.
pub use crate::limits::{
    MAX_ORDER_DELAY_TICKS, MAX_SKIPPED_TICKS, PAUSE_RESUME_TICKS, PAUSE_UNPAUSE_LOCK_TICKS,
};
pub const MAX_ORDER_DELAY: GameSpan = GameSpan::from_millis(1_000);
pub const PAUSE_RESUME: GameSpan = GameSpan::from_millis(3_000);
pub const PAUSE_UNPAUSE_LOCK: GameSpan = GameSpan::from_millis(30_000);
pub const MAX_QUEUED_ORDERS: usize = 32;
pub const MAX_ORDERS_PER_TICK: usize = 64;
pub const INVENTORY_SLOTS: usize = 6;
pub const BACKPACK_SLOTS: usize = 3;
pub const STASH_SLOTS: usize = 6;
pub const TOWN_PORTAL_SLOT: usize = 15;
pub const NEUTRAL_SLOT: usize = 16;
pub const MAX_NEUTRAL_TIERS: usize = 4;
pub const MAX_NEUTRAL_ARTIFACTS: usize = 8;
pub const MAX_NEUTRAL_ENCHANTMENTS: usize = 8;
pub const MAX_SEATS: usize = 10;
pub const MAX_ABILITY_SLOTS: usize = 8;
/// Most hidden abilities carried in [`crate::OwnUnitView::hidden_abilities`].
pub const MAX_HIDDEN_ABILITIES: usize = 32;
/// Physical modifier storage is independent of the projected movement-controller rows.
pub const MAX_MODIFIERS_PER_UNIT: usize = 128;
/// Effects a unit shows and holds no modifier for: that of the push that moves it, and one of its
/// seat, the Moon Shard it consumed. A boss, which has no seat, shows its journey instead.
pub const MAX_PROJECTED_EFFECTS_PER_UNIT: usize = 2;
pub const MAX_EFFECTS_PER_UNIT: usize = MAX_MODIFIERS_PER_UNIT + MAX_PROJECTED_EFFECTS_PER_UNIT;
/// A barrier is worn through one modifier each, so no unit wears more of them than it holds.
pub const MAX_BARRIERS_PER_UNIT: usize = MAX_MODIFIERS_PER_UNIT;
pub const MAX_VIEW_UNITS: usize = 4_096;
pub const MAX_PROJECTILES: usize = 4_096;
pub const MAX_GROUND_ZONES_VIEW: usize = 64;
pub const MAX_PORTALS: usize = 16;
pub const MAX_SIGHTS: usize = 256;
pub const MAX_LATER_FACTS: usize = 256;
pub const MAX_RESUMED_FATES: usize = 256;
pub const MAX_DRAFT_HEROES: usize = 32;
pub const MAX_TETHERS: usize = 128;
pub const MAX_TETHER_SPANS: usize = 128;
pub const MAX_SNAPSHOT_LOOT: usize = 4_096;
pub const MAX_STATIC_TREES: usize = 4_096;
pub const MAX_PLANTED_TREES: usize = 4_096;
pub const MAX_SHOP_ENTRIES: usize = 1_024;
pub const MAX_VIEW_STOCK: usize = 2 * MAX_SHOP_ENTRIES;
pub const MAX_ORDERS_TOLD: usize = MAX_SEATS * MAX_ORDERS_PER_TICK;
pub const MAX_SHOP_COMPONENTS: usize = 16;
pub const MAX_SHOP_RECIPES: usize = 8;
pub const MAX_TERRAIN_RUNS: usize = 262_144;
pub const MAX_OPAQUE_CELLS: usize = 262_144;
pub const MAX_SNAPSHOT_RUNES: usize = 1_024;
pub const MAX_RUNES_AT_SPOT: usize = 16;
pub const MAX_LOTUS_POOLS: usize = 16;
pub const MAX_SECRET_SHOPS: usize = 8;
pub const MAX_SHOP_ZONE_CORNERS: usize = 32;

/// A hero's bag: the inventory and the backpack.
pub const HERO_ITEM_SLOTS: usize = INVENTORY_SLOTS + BACKPACK_SLOTS;
/// A courier's bag: six main cargo slots and three extra cargo slots (nine total).
pub const COURIER_ITEM_SLOTS: usize = INVENTORY_SLOTS + BACKPACK_SLOTS;

/// Enabled boss lairs retained by one match and snapshot.
pub const MAX_LAIRS: usize = 8;
/// Scans one side has looking at once. Two charges, eight seconds a scan and 210 seconds a
/// recharge never come near it; only a cheat that refreshes the charges may, and a use past it
/// is refused.
pub const MAX_SCAN_RADARS: usize = 4;

/// Maximum simultaneous Relocate warnings.
pub const MAX_RELOCATE_WARNINGS: usize = 16;
pub const MAX_DENY_ISSUERS: usize = 32;

/// Window of damage a fallen hero's [`DeathRecap`](crate::DeathRecap) looks back over: Dota's
/// kill cam takes the blows up to ten seconds old, the tenth second included (probed in the
/// 7.42a client at the server's 30 ticks a second).
pub const RECAP_WINDOW: GameSpan = GameSpan::from_millis(10_000);
pub const RECAP_WINDOW_TICKS: u32 = TickRate::DOTA.ticks(RECAP_WINDOW).count();
/// Most sources a [`DeathRecap`](crate::DeathRecap) lists.
pub const MAX_RECAP_ROWS: usize = 5;
/// Most abilities and items a [`RecapRow`](crate::RecapRow) lists.
pub const MAX_RECAP_ENTRIES: usize = 5;
