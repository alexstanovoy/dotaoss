//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Tango (Shared) (`item_tango_single`).
//!
//! Covers: creation via sharing `item_tango` onto an allied hero, 40 s `duration_to_use` expiry
//! timer (still present at 38 s, vanishes past 40 s), full shareability (`put_item` to a second
//! ally), backpack/drop lifecycle, and non-VScript tree-eating (`legacy_non_vscript.rs` due to
//! VScript exporter gap on `OrderIr::UseItemPoint` for `DOTA_UNIT_TARGET_TREE` items) +
//! unpurchasable/unsellable checks; Tempest Double does not clone it.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, offset};

#[test]
fn tango_single_created_by_sharing_tango_and_expires_after_forty_seconds() {
    let (mut s, [giver, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item("item_tango"),
        Seat::rad(HeroId::LINA).offset(0, 120),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    // Casting item_tango on allied Lina hands her one item_tango_single (1 charge, 0s CD on Tango).
    s.hero(giver).use_item_on("item_tango", ally);
    s.advance(300.ms());
    s.observe(ally).item("item_tango_single").has.assert_true();
    s.observe(ally)
        .item("item_tango_single")
        .charges
        .assert_eq(1);

    // Still present at 38s; vanishes after 40s duration_to_use expires.
    s.advance(38.s());
    s.observe(ally).item("item_tango_single").has.assert_true();
    s.advance(3.s());
    s.observe(ally).item("item_tango_single").has.assert_false();
}

#[test]
fn tango_single_is_fully_shareable_backpackable_and_droppable() {
    let (mut s, [lina, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_tango_single"),
        Seat::rad(HeroId::SNIPER).offset(0, 120),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    // Can move to backpack and transfer to another ally.
    s.hero(lina)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(100.ms());
    s.observe(lina).item("item_tango_single").has.assert_true();

    s.hero(lina).put_item("item_tango_single", ally);
    s.advance(600.ms());
    s.observe(lina).item("item_tango_single").has.assert_false();
    s.observe(ally).item("item_tango_single").has.assert_true();

    s.hero(ally)
        .drop_item("item_tango_single", offset(ARENA_WEST, 0, 120));
    s.advance(600.ms());
    s.observe(ally).item("item_tango_single").has.assert_false();
}

#[test]
fn tango_single_is_not_cloned_onto_tempest_double() {
    let (mut s, [arc, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .item("item_quarterstaff")
            .item("item_tango_single"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(120))
        .until_cast();
    s.advance(200.ms());
    let dbl = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    // Control: the double clones an ordinary item (Quarterstaff) but not Tango (Shared).
    s.observe(dbl).item("item_quarterstaff").has.assert_true();
    s.observe(dbl).item("item_tango_single").has.assert_false();
}
