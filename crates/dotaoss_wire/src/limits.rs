//! Constraints on a decoded server stream.

pub use dotaoss_proto::limits::{
    COURIER_ITEM_SLOTS, HERO_ITEM_SLOTS, MAX_ABILITY_SLOTS, MAX_EFFECTS_PER_UNIT,
    MAX_EVENTS_PER_BATCH, MAX_LOTUS_POOLS, MAX_OPAQUE_CELLS, MAX_PLANTED_TREES, MAX_PROJECTILES,
    MAX_SEATS, MAX_SHOP_COMPONENTS, MAX_SHOP_RECIPES, MAX_SKIPPED_TICKS, MAX_SNAPSHOT_LOOT,
    MAX_SNAPSHOT_RUNES, MAX_STATIC_TREES, MAX_TERRAIN_RUNS,
};
/// Maximum visible units per snapshot and entity records retained: the most a
/// view lists.
pub const MAX_TRACKED_ENTITIES: usize = dotaoss_proto::MAX_VIEW_UNITS;
/// World units a projectile may lie past each map edge. Bodies, loot and trees
/// stay on open ground, but straight-line effects fly to their full reach from
/// an in-map caster without clamping; the margin covers the longest of them
/// with headroom while still rejecting corrupt coordinates.
pub const PROJECTILE_MAP_MARGIN: i32 = 2_048;
/// Messages a strict stream may deliver without a snapshot among them.
pub const MAX_MESSAGES_WITHOUT_SNAPSHOT: usize = 4_096;
