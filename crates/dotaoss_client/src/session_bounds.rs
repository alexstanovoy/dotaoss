//! Catalogue, replay, and retention bounds checked by a session.

use dotaoss_core::rules;
pub use dotaoss_proto::limits::{
    COURIER_ITEM_SLOTS, HERO_ITEM_SLOTS, MAX_ABILITY_SLOTS, MAX_EFFECTS_PER_UNIT,
    MAX_EVENTS_PER_BATCH, MAX_LOTUS_POOLS, MAX_OPAQUE_CELLS, MAX_PLANTED_TREES, MAX_PROJECTILES,
    MAX_SEATS, MAX_SHOP_COMPONENTS, MAX_SHOP_RECIPES, MAX_SKIPPED_TICKS, MAX_SNAPSHOT_LOOT,
    MAX_SNAPSHOT_RUNES, MAX_STATIC_TREES, MAX_TERRAIN_RUNS,
};

/// Maximum number of shop entries, one for each item there is.
pub const MAX_SHOP_ITEMS: usize = dotaoss_core::ITEMS.len();
/// Most items in the first recipe tree, including the item itself.
pub const MAX_RECIPE_TREE: usize = 64;
/// Maximum terrain axis accepted from match metadata.
pub const MAX_TERRAIN_AXIS: u32 = 512;
/// Maximum visible units per snapshot and entity records retained: the most a view lists.
pub const MAX_TRACKED_ENTITIES: usize = dotaoss_proto::MAX_VIEW_UNITS;
/// World units a projectile may lie past each map edge. Bodies, loot and trees
/// stay on open ground, but straight-line effects fly to their full reach from
/// an in-map caster without clamping; the margin covers the longest of them
/// with headroom while still rejecting corrupt coordinates.
pub const PROJECTILE_MAP_MARGIN: i32 = 2_048;
/// Messages a strict stream may deliver without a snapshot among them.
pub const MAX_MESSAGES_WITHOUT_SNAPSHOT: usize = 4_096;

/// A stash's slots.
pub const STASH_ITEM_SLOTS: usize = rules::STASH_SLOTS;
/// Number of own hero, stash, and courier item slots.
pub const OWN_ITEM_SLOTS: usize = HERO_ITEM_SLOTS + STASH_ITEM_SLOTS + COURIER_ITEM_SLOTS;
/// Maximum number of recent events retained.
pub const MAX_RECENT_EVENTS: usize = 64;
/// Largest accepted manual health or mana restoration report, in whole pool units.
pub const MAX_RESTORATION_REPORT: i32 = 1_000_000;

#[cfg(feature = "replay")]
const _: () = {
    assert!(MAX_SHOP_ITEMS == dotaoss_replay::match_info::MAX_SHOP_ITEMS);
    assert!(MAX_RECIPE_TREE == dotaoss_replay::match_info::MAX_RECIPE_TREE);
    assert!(MAX_TERRAIN_AXIS == dotaoss_replay::match_info::MAX_TERRAIN_AXIS);
};

#[cfg(any(feature = "transport", feature = "web"))]
const _: () = {
    assert!(MAX_TRACKED_ENTITIES == dotaoss_wire::limits::MAX_TRACKED_ENTITIES);
    assert!(PROJECTILE_MAP_MARGIN == dotaoss_wire::limits::PROJECTILE_MAP_MARGIN);
    assert!(MAX_MESSAGES_WITHOUT_SNAPSHOT == dotaoss_wire::limits::MAX_MESSAGES_WITHOUT_SNAPSHOT);
};
// What the data fixes stays within what the protocol and the client allow, so
// that growing the data past a bound fails the build, not a match.
const _: () = {
    assert!(dotaoss_core::ITEMS.len() <= dotaoss_proto::MAX_SHOP_ENTRIES);
    let mut at = 0;
    while at < dotaoss_core::HEROES.len() {
        assert!(shown_abilities(dotaoss_core::HEROES[at].abilities) <= MAX_ABILITY_SLOTS);
        at += 1;
    }
    let mut item = 0;
    while item < dotaoss_core::ITEMS.len() {
        let def = &dotaoss_core::ITEMS[item];
        assert!(def.components.len() <= MAX_SHOP_COMPONENTS);
        assert!(def.alternatives.len() <= MAX_SHOP_RECIPES);
        let mut recipe = 0;
        while recipe < def.alternatives.len() {
            assert!(def.alternatives[recipe].parts.len() <= MAX_SHOP_COMPONENTS);
            recipe += 1;
        }
        assert!(recipe_tree(item) <= MAX_RECIPE_TREE);
        item += 1;
    }
};

/// The abilities of a kit a client can see. A hidden one (an off-stance discipline's) waits in
/// the server's ability book until a layout shows it in one of the slots the protocol bounds.
const fn shown_abilities(kit: &[dotaoss_proto::AbilityId]) -> usize {
    let mut shown = 0;
    let mut at = 0;
    while at < kit.len() {
        if !dotaoss_core::ABILITIES[kit[at].0 as usize].hidden {
            shown += 1;
        }
        at += 1;
    }
    shown
}

/// Items an item's first recipe lays out, itself and the parts of its parts
/// included: what the client checks a shop's entries against.
const fn recipe_tree(item: usize) -> usize {
    let parts = dotaoss_core::ITEMS[item].components;
    let mut tree = 1;
    let mut at = 0;
    while at < parts.len() {
        tree += recipe_tree(parts[at].0 as usize);
        at += 1;
    }
    tree
}
