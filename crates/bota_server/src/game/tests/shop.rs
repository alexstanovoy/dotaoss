//! Internal `replenish_mana` non-positive amount guard.
//! Behavioral shop, stash, ground drop, and handling tests live in
//! `crates/bota_e2e/tests/items_shop/`.

use bota_proto::{ItemId, Target};

use super::support::match_hero;

/// A restoration of no mana is no use of the item: refused, never a panic.
#[test]
fn restoring_no_mana_is_refused_not_a_panic() {
    let (mut world, hero) = match_hero();
    for mana in [0, -1] {
        let with = bota_proto::Inflictor::Item(ItemId::MANGO);
        assert!(!world.replenish_mana(hero, Target::None, mana, (with, 0)));
    }
}
