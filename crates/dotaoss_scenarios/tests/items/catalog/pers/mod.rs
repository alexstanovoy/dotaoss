//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Perseverance
//! (`item_pers`).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Perseverance (`item_pers`, 1400g = Ring of Health 700 + Void Stone 700, 0 recipe):
/// +5.5 HP regen/s, +2.25 mana regen/s.
/// Tests auto-combine from components via `AddItemByName`, 3-beat HP & mana regen timelines,
/// 2x stacking (+11.0 HP/s, +4.5 mana/s), Break/Mute persistence, backpack loss + 6s mute, drop.
#[test]
fn pers_auto_combine_regen_timelines_stacking_backpack_and_drop() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(500)),
    ])
    .passive()
    .build();

    // L1 Lion: base HP regen = 0.5 + 18*0.1 = 2.3/s; base mana regen = 19*0.05 = 0.95/s.
    // Auto-combine from Ring of Health + Void Stone -> Perseverance.
    s.hero(lion)
        .item("item_ring_of_health")
        .item("item_void_stone");
    s.advance(100.ms());
    s.observe(lion).item("item_pers").has.assert_true();
    s.observe(lion)
        .item("item_ring_of_health")
        .has
        .assert_false();
    s.observe(lion).item("item_void_stone").has.assert_false();

    // 1x Perseverance: HP regen = 2.3 + 5.5 = 7.8/s; Mana regen = 0.95 + 2.25 = 3.20/s.
    // 3 mid-beat reads at 5s (+39 HP / +16 mana), 10s (+78 HP / +32 mana), 15s (+117 HP / +48 mana).
    s.set_hp(lion, 100);
    s.set_mana(lion, 50);
    s.advance(5.s());
    s.observe(lion)
        .hp
        .assert_in(Interval::data("1x Pers HP: 100 + 5s*7.8 = 139", 138..=140));
    s.observe(lion)
        .mana
        .assert_in(Interval::data("1x Pers Mana: 50 + 5s*3.2 = 66", 65..=67));
    s.advance(5.s());
    s.observe(lion)
        .hp
        .assert_in(Interval::data("1x Pers HP: 100 + 10s*7.8 = 178", 177..=179));
    s.observe(lion)
        .mana
        .assert_in(Interval::data("1x Pers Mana: 50 + 10s*3.2 = 82", 81..=83));
    s.advance(5.s());
    s.observe(lion)
        .hp
        .assert_in(Interval::data("1x Pers HP: 100 + 15s*7.8 = 217", 216..=218));
    s.observe(lion)
        .mana
        .assert_in(Interval::data("1x Pers Mana: 50 + 15s*3.2 = 98", 97..=99));

    // 2x Perseverance: stacks additively -> HP regen = 13.3/s (+53.2 in 4s), Mana = 5.45/s (+21.8 in 4s).
    s.hero(lion).item("item_pers");
    s.advance(100.ms());
    s.hero(axe).control(lion, ControlKind::Break, 4.5.s());
    s.hero(axe).control(lion, ControlKind::Mute, 4.5.s());
    s.set_hp(lion, 100);
    s.set_mana(lion, 50);
    s.advance(4.s());
    s.observe(lion).hp.assert_in(Interval::data(
        "2x Pers under Break+Mute HP: 100 + 4s*13.3 = 153.2",
        152..=155,
    ));
    s.observe(lion).mana.assert_in(Interval::data(
        "2x Pers under Break+Mute Mana: 50 + 4s*5.45 = 71.8",
        70..=73,
    ));
    s.advance(1.s());

    // Backpack slot 0 -> slot 6: drops to 1x Pers (7.8 HP/s, 3.2 mana/s); wait 5.5s -> return -> muted 6s.
    s.hero(lion)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.set_hp(lion, 100);
    s.set_mana(lion, 50);
    s.advance(5.s()); // still inside 6s mute -> only 1x Pers active (+39 HP / +16 mana)
    s.observe(lion).hp.assert_in(Interval::data(
        "Backpacked copy muted during 5s: 100 + 5s*7.8 = 139",
        138..=140,
    ));
    s.observe(lion).mana.assert_in(Interval::data(
        "Backpacked copy muted during 5s: 50 + 5s*3.2 = 66",
        65..=67,
    ));

    // Drop both copies adjacent -> returns to base regen (2.3 HP/s, 0.95 mana/s).
    s.advance(1.5.s());
    s.hero(lion).drop_item("item_pers", arena_offset(40, 0));
    s.advance(400.ms());
    s.hero(lion).drop_item("item_pers", arena_offset(40, 40));
    s.advance(400.ms());
    s.observe(lion).item("item_pers").has.assert_false();
    s.set_hp(lion, 100);
    s.set_mana(lion, 50);
    s.advance(4.s());
    s.observe(lion).hp.assert_in(Interval::data(
        "Base Lion HP: 100 + 4s*2.3 = 109.2",
        108..=111,
    ));
    s.observe(lion).mana.assert_in(Interval::data(
        "Base Lion Mana: 50 + 4s*0.95 = 53.8",
        52..=55,
    ));
}

/// Foreign-owned Perseverance is muted when given to an ally; Manta illusions inherit HP regen
/// from Perseverance.
#[test]
fn pers_foreign_owner_mute_and_illusion_regen() {
    let (mut s, [lion, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_pers")
            .item("item_manta"),
        Seat::rad(HeroId::LION).level(1).at(arena_offset(0, 110)),
    ])
    .passive()
    .build();

    // Lion + Manta (+10 STR = +1.0 HP/s, +10 INT = +0.5 mana/s) + Pers (+5.5 HP/s, +2.25 mana/s)
    // = 8.8 HP/s (base without Pers = 3.3/s). Over 5s from 200 HP: +44 HP -> 244 (without Pers: 216.5).
    s.set_hp(lion, 200);
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.unit(ill).stop();
    s.set_hp(ill, 200);
    s.advance(5.s());
    s.observe(ill).hp.assert_in(Interval::data(
        "Manta illusion inherits Pers HP regen: 200 + 5s*8.8 = 244",
        242..=246,
    ));

    // Give Perseverance to ally Lion: foreign-owned -> muted -> stays at base 2.3 HP/s & 0.95 mana/s.
    s.hero(lion).put_item("item_pers", ally);
    s.advance(500.ms());
    s.observe(ally).item("item_pers").has.assert_true();
    s.set_hp(ally, 100);
    s.set_mana(ally, 50);
    s.advance(4.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Foreign Pers muted on ally HP: 100 + 4s*2.3 = 109.2",
        108..=111,
    ));
    s.observe(ally).mana.assert_in(Interval::data(
        "Foreign Pers muted on ally Mana: 50 + 4s*0.95 = 53.8",
        52..=55,
    ));
}
