//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Point Booster
//! (`item_point_booster`).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset};

/// L1 Lion: base HP 200 + 18*20 = 560, base mana 75 + 19*12 = 303.
/// Point Booster (`item_point_booster`, 1200g, Secret Shop): +175 max HP, +175 max mana.
/// Tests equip, 2x stacking (+350/+350), backpack immediate loss + 6s mute on return, drop adjacent,
/// and status immunity (Break/Mute/Silence/Hex).
#[test]
fn point_booster_hp_mana_stacking_backpack_drop_and_status_immunity() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(400)),
    ])
    .passive()
    .build();

    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);

    // 1x Point Booster: +175 HP (735), +175 mana (478).
    s.hero(lion).item("item_point_booster");
    s.advance(100.ms());
    s.observe(lion).item("item_point_booster").has.assert_true();
    s.observe(lion).max_hp.assert_eq(735);
    s.observe(lion).max_mana.assert_eq(478);

    // 2x Point Booster: +350 HP (910), +350 mana (653).
    s.hero(lion).item("item_point_booster");
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(910);
    s.observe(lion).max_mana.assert_eq(653);

    // Break, Mute, Silence, Hex keep HP & mana bonuses intact.
    for ctrl in [
        ControlKind::Break,
        ControlKind::Mute,
        ControlKind::Silence,
        ControlKind::Hex,
    ] {
        s.hero(axe).control(lion, ctrl, 1.s());
        s.advance(100.ms());
        s.observe(lion).max_hp.assert_eq(910);
        s.observe(lion).max_mana.assert_eq(653);
        s.advance(1.1.s());
    }

    // Backpack slot 0 -> slot 6: immediate loss (-175/-175); wait 5.5s, return slot 6 -> slot 0: 6s mute then restored.
    s.hero(lion)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(lion).max_hp.assert_eq(735);
    s.observe(lion).max_mana.assert_eq(478);
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.observe(lion).max_hp.assert_eq(735);
    s.observe(lion).max_mana.assert_eq(478);
    s.advance(3.2.s());
    s.observe(lion).max_hp.assert_eq(910);
    s.observe(lion).max_mana.assert_eq(653);

    // Drop both copies adjacent -> back to 560 / 303.
    s.hero(lion)
        .drop_item("item_point_booster", arena_offset(40, 0));
    s.advance(400.ms());
    s.observe(lion).max_hp.assert_eq(735);
    s.observe(lion).max_mana.assert_eq(478);
    s.hero(lion)
        .drop_item("item_point_booster", arena_offset(40, 40));
    s.advance(400.ms());
    s.observe(lion)
        .item("item_point_booster")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);
}

/// Manta illusions inherit flat +175 max HP and +175 max mana from Point Booster; foreign-owned
/// copy given to an ally grants +0/+0.
#[test]
fn point_booster_illusion_inheritance_and_foreign_owner_mute() {
    let (mut s, [lion, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_point_booster")
            .item("item_manta"),
        Seat::rad(HeroId::SVEN).level(1).at(arena_offset(0, 110)),
    ])
    .passive()
    .build();

    // Lion (560 HP, 303 mana) + Manta (+200 HP, +120 mana) + Point Booster (+175 HP, +175 mana) = 935 / 598.
    s.observe(lion).max_hp.assert_eq(935);
    s.observe(lion).max_mana.assert_eq(598);
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_hp.assert_eq(935);
    s.observe(ill).max_mana.assert_eq(598);

    // Give to ally Sven (base 680 HP, 267 mana): foreign-owned -> muted -> stays 680 / 267.
    s.observe(ally).max_hp.assert_eq(680);
    s.observe(ally).max_mana.assert_eq(267);
    s.hero(lion).put_item("item_point_booster", ally);
    s.advance(500.ms());
    s.observe(ally).item("item_point_booster").has.assert_true();
    s.observe(ally).max_hp.assert_eq(680);
    s.observe(ally).max_mana.assert_eq(267);
}
