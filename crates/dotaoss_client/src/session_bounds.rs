//! Catalogue, replay, and retention bounds checked by a session.

use dotaoss_core::rules;
pub use dotaoss_replay::match_info::{MAX_RECIPE_TREE, MAX_SHOP_ITEMS, MAX_TERRAIN_AXIS};
pub use dotaoss_wire::limits::*;

/// A stash's slots.
pub const STASH_ITEM_SLOTS: usize = rules::STASH_SLOTS;
/// Number of own hero, stash, and courier item slots.
pub const OWN_ITEM_SLOTS: usize = HERO_ITEM_SLOTS + STASH_ITEM_SLOTS + COURIER_ITEM_SLOTS;
/// Maximum number of recent events retained.
pub const MAX_RECENT_EVENTS: usize = 64;
/// Largest accepted manual health or mana restoration report, in whole pool units.
pub const MAX_RESTORATION_REPORT: i32 = 1_000_000;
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
