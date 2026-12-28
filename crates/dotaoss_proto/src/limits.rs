//! Every bound of the protocol: how large a frame may be, how much a seat may
//! ask of a tick, how long a name or a line may be, and how many entries each
//! collection of a message holds.
//!
//! A server keeps to these when it builds a message and a client refuses a
//! message past them, so a legal view is never refused and a hostile stream
//! never makes a client grow without end. They are hashed into `BUILD_ID`, so
//! two builds that disagree on one part cleanly at the raw preamble.
//!
//! A bound that the data fixes (a recipe's parts, the items of the shop) is
//! checked against the data where the data lives, with a `const` assertion.
//! A bound a client keeps for its own sake, as a guard against a hostile
//! server, lives in the client library and says what margin it keeps over
//! the ones here.

/// Declares the protocol limits hashed into `BUILD_ID`.
macro_rules! limits {
    ($($(#[$doc:meta])* $name:ident: $ty:ty = $value:expr;)*) => {
        $($(#[$doc])* pub const $name: $ty = $value;)*
    };
}

limits! {
    /// Largest payload accepted in one frame, in bytes.
    MAX_PAYLOAD_LEN: usize = 4 * 1024 * 1024;
    /// Largest payload a client may send in one frame, in bytes: a `Hello`
    /// with the longest name a client announces is about a tenth of it. A
    /// server closes a connection whose frame announces more, before reading
    /// it.
    MAX_CLIENT_PAYLOAD_LEN: usize = 1024;

    /// Most ticks an order may wait past the earliest tick it could take
    /// effect on, base and jitter together.
    MAX_ORDER_DELAY_TICKS: u32 = crate::TickRate::DOTA.ticks(crate::MAX_ORDER_DELAY).count();
    /// Most orders one unit holds queued (Dota's Shift-queue) behind the one
    /// it carries out.
    MAX_QUEUED_ORDERS: usize = crate::game_limits::MAX_QUEUED_ORDERS;
    /// Most orders of one seat that may take effect on one tick, its units
    /// and queued orders together.
    MAX_ORDERS_PER_TICK: usize = crate::game_limits::MAX_ORDERS_PER_TICK;

    /// Most bytes of memory a reader may hold for one frame it decodes: twenty
    /// times the payload at most. A byte of the wire stands for at most about
    /// thirty bytes of a decoded element, so the collections are bounded by
    /// both their length and their weight, asserted below for the heaviest.
    MAX_DECODED_BYTES: usize = 80 * 1024 * 1024;

    /// Longest name a seat holder is shown under, in UTF-8 bytes; a longer
    /// one is cut at the last whole character within it.
    MAX_SHOWN_NAME_BYTES: usize = 32;
    /// Longest name, in bytes, the client library announces in a hello and
    /// the server takes a seat reservation under; a longer one is refused
    /// there. The server cuts what it shows to [`MAX_SHOWN_NAME_BYTES`].
    MAX_ANNOUNCED_NAME_BYTES: usize = 64;
    /// Longest chat line, in bytes of UTF-8.
    MAX_CHAT_BYTES: usize = 512;
    /// Longest chat line in characters as a reader counts them (extended
    /// grapheme clusters).
    MAX_CHAT_GRAPHEMES: usize = 127;

    /// Inventory slots, where items work.
    INVENTORY_SLOTS: usize = crate::game_limits::INVENTORY_SLOTS;
    /// Backpack slots, where items are carried inert.
    BACKPACK_SLOTS: usize = crate::game_limits::BACKPACK_SLOTS;
    /// Stash slots at the home shop.
    STASH_SLOTS: usize = crate::game_limits::STASH_SLOTS;
    /// The number of a hero's town portal slot, after the inventory, the
    /// backpack and the stash: [`ItemSlot::TOWN_PORTAL`](crate::ItemSlot).
    TOWN_PORTAL_SLOT: usize = crate::game_limits::TOWN_PORTAL_SLOT;

    /// Most seats in one match.
    MAX_SEATS: usize = crate::game_limits::MAX_SEATS;
    /// Most ability slots on any unit.
    MAX_ABILITY_SLOTS: usize = crate::game_limits::MAX_ABILITY_SLOTS;
    /// Most hidden abilities disclosed on one unit.
    MAX_HIDDEN_ABILITIES: usize = crate::game_limits::MAX_HIDDEN_ABILITIES;
    /// Stored modifiers, and what a unit shows without one: a movement and a consumed upgrade.
    MAX_EFFECTS_PER_UNIT: usize = crate::game_limits::MAX_EFFECTS_PER_UNIT;
    /// Damage barriers one unit wears: one for each modifier at most.
    MAX_BARRIERS_PER_UNIT: usize = crate::game_limits::MAX_BARRIERS_PER_UNIT;
    /// Specific allied units named as permitted deny issuers on one unit.
    MAX_DENY_ISSUERS: usize = crate::game_limits::MAX_DENY_ISSUERS;
    /// Most units one view lists.
    MAX_VIEW_UNITS: usize = crate::game_limits::MAX_VIEW_UNITS;
    /// Most projectiles one view lists.
    MAX_PROJECTILES: usize = crate::game_limits::MAX_PROJECTILES;
    /// Most ground items one view lists.
    MAX_SNAPSHOT_LOOT: usize = crate::game_limits::MAX_SNAPSHOT_LOOT;
    /// Most trees a match starts with.
    MAX_STATIC_TREES: usize = crate::game_limits::MAX_STATIC_TREES;
    /// Most trees planted in a match at once.
    MAX_PLANTED_TREES: usize = crate::game_limits::MAX_PLANTED_TREES;
    /// Maximum skipped entries in one snapshot. This wire allocation bound is rate independent.
    MAX_SKIPPED_TICKS: usize = 900;
    /// Most events in one batch: an atomic tick frame can hold both its own batch
    /// and a skipped-ticks event batch (at most 56 bytes inline each), plus skipped
    /// headers and three times the payload reserved for nested credits, staying
    /// within 80 MiB. Fixed across architectures so clients and servers share the
    /// same wire limit.
    MAX_EVENTS_PER_BATCH: usize = 636_378;
    /// Most entries in the shop of a match: room for every item there is.
    MAX_SHOP_ENTRIES: usize = crate::game_limits::MAX_SHOP_ENTRIES;
    /// Most shelves of limited stock a view lists: both sides' for every entry
    /// of the shop.
    MAX_VIEW_STOCK: usize = crate::game_limits::MAX_VIEW_STOCK;
    /// Most orders told as accepted on one tick: every seat's.
    MAX_ORDERS_TOLD: usize = crate::game_limits::MAX_ORDERS_TOLD;
    /// Most components one shop entry lists.
    MAX_SHOP_COMPONENTS: usize = crate::game_limits::MAX_SHOP_COMPONENTS;
    /// Most other recipes one shop entry may list.
    MAX_SHOP_RECIPES: usize = crate::game_limits::MAX_SHOP_RECIPES;
    /// Most runs of a map's terrain.
    MAX_TERRAIN_RUNS: usize = crate::game_limits::MAX_TERRAIN_RUNS;
    /// Most opaque cells of a map.
    MAX_OPAQUE_CELLS: usize = crate::game_limits::MAX_OPAQUE_CELLS;
    /// Most runes one view lists: a jungle Bounty Rune lies until somebody takes
    /// it, and a spot holds [`MAX_RUNES_AT_SPOT`] at most.
    MAX_SNAPSHOT_RUNES: usize = crate::game_limits::MAX_SNAPSHOT_RUNES;
    /// Most runes that lie at one rune spot together; a spawn that would pass
    /// it is skipped.
    MAX_RUNES_AT_SPOT: usize = crate::game_limits::MAX_RUNES_AT_SPOT;
    /// Most Lotus Pools one view lists.
    MAX_LOTUS_POOLS: usize = crate::game_limits::MAX_LOTUS_POOLS;
    /// Secret-shop trigger volumes in one match.
    MAX_SECRET_SHOPS: usize = crate::game_limits::MAX_SECRET_SHOPS;
    /// Corners of one convex shop trigger footprint.
    MAX_SHOP_ZONE_CORNERS: usize = crate::game_limits::MAX_SHOP_ZONE_CORNERS;
    /// Most enabled boss lairs in one snapshot.
    MAX_LAIRS: usize = crate::game_limits::MAX_LAIRS;
    /// Opaque bot version bytes, independent of the displayed seat name.
    MAX_VERSION_LEN: usize = 32;
    /// Most scans of one side a view lists as looking.
    MAX_SCAN_RADARS: usize = crate::game_limits::MAX_SCAN_RADARS;
    /// Most neutral crafting tiers carried on one player view.
    MAX_NEUTRAL_TIERS: usize = crate::game_limits::MAX_NEUTRAL_TIERS;
    /// Most neutral artifact options in one offer.
    MAX_NEUTRAL_ARTIFACTS: usize = crate::game_limits::MAX_NEUTRAL_ARTIFACTS;
    /// Most neutral enchantment options in one offer.
    MAX_NEUTRAL_ENCHANTMENTS: usize = crate::game_limits::MAX_NEUTRAL_ENCHANTMENTS;
    /// Most ground zones one view lists.
    MAX_GROUND_ZONES_VIEW: usize = crate::MAX_GROUND_ZONES_VIEW;
    /// Most portal pairs one view lists.
    MAX_PORTALS: usize = crate::game_limits::MAX_PORTALS;
    /// Most temporary FOW viewers one view lists.
    MAX_SIGHTS: usize = crate::game_limits::MAX_SIGHTS;
    /// Most post-freeze extension facts one view lists.
    MAX_LATER_FACTS: usize = crate::game_limits::MAX_LATER_FACTS;
    /// Most recent order fates reported in [`crate::ServerMsg::Resumed`].
    MAX_RESUMED_FATES: usize = crate::game_limits::MAX_RESUMED_FATES;
    /// Most hero bans or hidden picks carried in [`crate::DraftFacts`].
    MAX_DRAFT_HEROES: usize = crate::game_limits::MAX_DRAFT_HEROES;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "T (const assert): compile-time asserted <= u16::MAX below"
    )]
    PAUSE_RESUME_TICKS: u16 = crate::TickRate::DOTA.ticks(crate::PAUSE_RESUME).count() as u16;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "T (const assert): compile-time asserted <= u16::MAX below"
    )]
    PAUSE_UNPAUSE_LOCK_TICKS: u16 = crate::TickRate::DOTA.ticks(crate::PAUSE_UNPAUSE_LOCK).count() as u16;
    /// Most illusions one tick's replay side facts name the hero of: any unit of a view may be one.
    MAX_SIDE_IMAGES: usize = crate::game_limits::MAX_VIEW_UNITS;
    /// Most units one tick's replay side facts give the enemy-facing ability bar of: any unit of a
    /// view may have one, each of at most [`MAX_ABILITY_SLOTS`] abilities.
    MAX_SIDE_BARS: usize = crate::game_limits::MAX_VIEW_UNITS;
    /// Most items a seat's quickbuy holds in a recording; Dota's client shows eight or fewer.
    MAX_QUICKBUY_ITEMS: usize = 32;
    /// Most sources a death recap lists.
    MAX_RECAP_ROWS: usize = crate::game_limits::MAX_RECAP_ROWS;
    /// Most abilities and items one row of a death recap lists.
    MAX_RECAP_ENTRIES: usize = crate::game_limits::MAX_RECAP_ENTRIES;
    /// Most heroes banned during a Captains Mode draft (7.42a: 14 bans).
    MAX_CM_BANS: usize = 14;
    /// Most heroes drafted by one side in Captains Mode (5 per team).
    MAX_CM_TEAM_PICKS: usize = 5;
}

pub use crate::game_limits::{COURIER_ITEM_SLOTS, HERO_ITEM_SLOTS};

// What the heaviest collections hold, element sizes included, fits what a frame may make a reader
// hold: a bound that grows (or an element that does) fails the build, not a reader.
const _: () = {
    use core::mem::size_of;
    let unit = size_of::<crate::UnitView>()
        + MAX_EFFECTS_PER_UNIT * size_of::<crate::EffectView>()
        + MAX_BARRIERS_PER_UNIT * size_of::<crate::BarrierView>()
        + MAX_DENY_ISSUERS * size_of::<crate::EntityId>()
        + MAX_QUEUED_ORDERS * size_of::<crate::Order>()
        + HERO_ITEM_SLOTS * size_of::<Option<crate::ItemView>>()
        + MAX_ABILITY_SLOTS * size_of::<crate::AbilityView>()
        + MAX_HIDDEN_ABILITIES * size_of::<crate::AbilityView>();
    // Compact wire view footprint invariants.
    assert!(crate::Beat::PER_TICK == 1_000);
    assert!(size_of::<crate::UnitActionView>() <= 32);
    assert!(size_of::<crate::EffectView>() <= 48);
    assert!(size_of::<crate::GroundZoneView>() <= 64);
    assert!(size_of::<crate::EventKind>() <= 56);
    // A hero's fall names its assists as one bit for each seat.
    assert!(MAX_SEATS <= u16::BITS as usize);
    assert!(MAX_VIEW_UNITS * unit <= MAX_DECODED_BYTES);
    // An atomic Tick frame can carry both its own event batch and skipped-tick event batches.
    assert!(
        2 * MAX_EVENTS_PER_BATCH * size_of::<crate::EventKind>()
            + MAX_SKIPPED_TICKS * size_of::<crate::SkippedTick>()
            + 3 * MAX_PAYLOAD_LEN
            <= MAX_DECODED_BYTES
    );
    assert!(MAX_SNAPSHOT_LOOT * size_of::<crate::LootView>() <= MAX_DECODED_BYTES);
    assert!(MAX_SNAPSHOT_RUNES * size_of::<crate::RuneView>() <= MAX_DECODED_BYTES);
    assert!(MAX_PROJECTILES * size_of::<crate::ProjectileView>() <= MAX_DECODED_BYTES);
    assert!(
        crate::game_limits::MAX_TETHERS
            * crate::game_limits::MAX_TETHER_SPANS
            * size_of::<crate::TetherSpan>()
            <= MAX_DECODED_BYTES
    );
    assert!(MAX_LAIRS * size_of::<crate::LairView>() <= MAX_DECODED_BYTES);
    assert!(MAX_PORTALS * size_of::<crate::PortalView>() <= MAX_DECODED_BYTES);
    assert!(MAX_SIGHTS * size_of::<crate::SightView>() <= MAX_DECODED_BYTES);
    assert!(MAX_RESUMED_FATES * size_of::<crate::OrderFate>() <= MAX_DECODED_BYTES);
    assert!(
        2 * (size_of::<crate::ScanView>() + MAX_SCAN_RADARS * size_of::<crate::RadarView>())
            <= MAX_DECODED_BYTES
    );
    assert!(
        MAX_SEATS
            * MAX_NEUTRAL_TIERS
            * (size_of::<crate::NeutralOfferView>()
                + MAX_NEUTRAL_ARTIFACTS * size_of::<crate::ItemId>()
                + MAX_NEUTRAL_ENCHANTMENTS * size_of::<crate::NeutralEnchantmentView>())
            <= MAX_DECODED_BYTES
    );
    assert!(MAX_ORDERS_TOLD * size_of::<crate::SlotOrder>() <= MAX_DECODED_BYTES);
    // An order's place is told as a `u16`.
    assert!(MAX_ORDERS_TOLD <= u16::MAX as usize + 1);
    assert!(MAX_QUICKBUY_ITEMS * size_of::<crate::QuickbuyItem>() <= MAX_DECODED_BYTES);
    // The side facts of one tick are one record: both lists, every bar full, fit a frame and
    // what a reader may hold for it.
    let image = size_of::<(crate::EntityId, crate::EntityId)>();
    let bar = size_of::<(crate::EntityId, Vec<crate::AbilityId>)>()
        + MAX_ABILITY_SLOTS * size_of::<crate::AbilityId>();
    assert!(MAX_SIDE_IMAGES * image + MAX_SIDE_BARS * bar <= MAX_DECODED_BYTES);
    let image_wire = 2 * 2 * 5;
    let bar_wire = 2 * 5 + 1 + MAX_ABILITY_SLOTS * 3;
    assert!(MAX_SIDE_IMAGES * image_wire + MAX_SIDE_BARS * bar_wire <= MAX_PAYLOAD_LEN);
    // Two handle varints, an ability byte and the item-mask varint per row.
    assert!(MAX_VIEW_UNITS * (2 * 5 + 1 + 5) + 16 <= MAX_PAYLOAD_LEN);
    assert!(
        MAX_VIEW_UNITS * size_of::<(crate::EntityId, crate::WorkshopCastability)>()
            <= MAX_DECODED_BYTES
    );
};

const _: () = {
    assert!(MAX_CLIENT_PAYLOAD_LEN <= MAX_PAYLOAD_LEN);
    assert!(TOWN_PORTAL_SLOT == INVENTORY_SLOTS + BACKPACK_SLOTS + STASH_SLOTS);
    assert!(TOWN_PORTAL_SLOT == crate::ItemSlot::TOWN_PORTAL.index() as usize);
    assert!(crate::game_limits::NEUTRAL_SLOT == crate::ItemSlot::NEUTRAL.index() as usize);
    assert!(crate::TickRate::DOTA.ticks(crate::PAUSE_RESUME).count() <= u16::MAX as u32);
    assert!(
        crate::TickRate::DOTA
            .ticks(crate::PAUSE_UNPAUSE_LOCK)
            .count()
            <= u16::MAX as u32
    );
};
