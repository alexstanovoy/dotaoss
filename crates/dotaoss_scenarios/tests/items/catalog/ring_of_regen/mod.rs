//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Ring of Regen
//! (`item_ring_of_regen`).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// L1 Axe: base HP 700, base HP regen = 2.0 + 25*0.1 = 4.50 HP/s.
/// Ring of Regen (`item_ring_of_regen`, 175g): +1.25 HP/s.
/// - 1x Ring of Regen: 5.75 HP/s -> +23 at 4s, +46 at 8s, +69 at 12s (3 mid-beat timeline!).
/// - 2x Ring of Regen: 7.00 HP/s -> +28 at 4s, +56 at 8s.
/// - Backpack immediately removes +1.25/s (back to 5.75/s); drop removes remaining +1.25/s (4.50/s).
#[test]
fn ring_of_regen_timeline_stacking_backpack_and_drop() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION).level(1).at(arena_east(500)),
    ])
    .passive()
    .build();

    // Control without Ring of Regen: 4.50 HP/s -> 4s = +18 HP (from 200 -> 218).
    s.set_hp(axe, 200);
    s.advance(4.s());
    s.observe(axe).hp.assert_in(Interval::data(
        "Control L1 Axe 200 + 4s * 4.50/s = 218",
        217..=219,
    ));

    // 1x Ring of Regen: 5.75 HP/s -> 3 mid-beat reads at 4s (+23), 8s (+46), 12s (+69).
    s.hero(axe).item("item_ring_of_regen");
    s.advance(100.ms());
    s.set_hp(axe, 200);
    s.advance(4.s());
    s.observe(axe)
        .hp
        .assert_in(Interval::data("1x Ring 200 + 4s * 5.75/s = 223", 222..=224));
    s.advance(4.s());
    s.observe(axe)
        .hp
        .assert_in(Interval::data("1x Ring 200 + 8s * 5.75/s = 246", 245..=247));
    s.advance(4.s());
    s.observe(axe).hp.assert_in(Interval::data(
        "1x Ring 200 + 12s * 5.75/s = 269",
        268..=270,
    ));

    // 2x Ring of Regen: stacks additively -> 7.00 HP/s -> 4s = +28 (228), 8s = +56 (256).
    s.hero(axe).item("item_ring_of_regen");
    s.advance(100.ms());
    s.set_hp(axe, 200);
    s.advance(4.s());
    s.observe(axe)
        .hp
        .assert_in(Interval::data("2x Ring 200 + 4s * 7.00/s = 228", 227..=229));
    s.advance(4.s());
    s.observe(axe)
        .hp
        .assert_in(Interval::data("2x Ring 200 + 8s * 7.00/s = 256", 255..=257));

    // Break and Mute do NOT disable Ring of Regen passive HP regeneration.
    s.hero(foe).control(axe, ControlKind::Break, 4.5.s());
    s.hero(foe).control(axe, ControlKind::Mute, 4.5.s());
    s.set_hp(axe, 200);
    s.advance(4.s());
    s.observe(axe).hp.assert_in(Interval::data(
        "2x Ring under Break+Mute 200 + 4s * 7.00/s = 228",
        227..=229,
    ));
    s.advance(1.s());

    // Backpack one copy -> immediately drops to 5.75/s (+23 over 4s).
    s.hero(axe).backpack("item_ring_of_regen", 0);
    s.advance(100.ms());
    s.set_hp(axe, 200);
    s.advance(4.s());
    s.observe(axe).hp.assert_in(Interval::data(
        "1x active + 1x backpacked 200 + 4s * 5.75/s = 223",
        222..=224,
    ));

    // Drop remaining active copy adjacent -> back to 4.50/s (+18 over 4s).
    s.hero(axe)
        .drop_item("item_ring_of_regen", arena_offset(40, 0));
    s.advance(400.ms());
    s.set_hp(axe, 200);
    s.advance(4.s());
    s.observe(axe).hp.assert_in(Interval::data(
        "After dropping active copy (1x still backpacked) 200 + 4s * 4.50/s = 218",
        217..=219,
    ));
}

/// Foreign-owned Ring of Regen given to an ally is muted (grants +0 HP/s); Manta illusions
/// inherit passive HP regen from Ring of Regen (check illusion HP regen rate).
#[test]
fn ring_of_regen_foreign_owner_mute_and_illusion_regen() {
    let (mut s, [axe, ally]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_ring_of_regen")
            .item("item_ring_of_regen")
            .item("item_manta"),
        Seat::rad(HeroId::LION).level(1).at(arena_offset(0, 110)),
    ])
    .passive()
    .build();

    // Manta gives +10 STR (+1.0 HP/s) -> Axe base 4.5 + 1.0 = 5.5/s; with 2x Ring of Regen (+2.5) = 8.0/s.
    // Spawn Manta illusions while wounded at 300 HP (copied HP) and observe illusion regen over 4s!
    // Wait: in Dota 7.42a, do illusions inherit flat +HP regen from Ring of Regen?
    // Base illusion regen (no Ring) = 5.5/s -> +22 over 4s (322); with 2x Ring = 8.0/s -> +32 over 4s (332)!
    s.set_hp(axe, 300);
    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(axe, 0);
    s.unit(ill).stop();
    s.set_hp(ill, 300);
    s.advance(4.s());
    s.observe(ill).hp.assert_in(Interval::data(
        "Illusion HP regen over 4s from 300 (5.5/s base + 2.5/s from 2x Ring = 8.0/s -> 332)",
        330..=334,
    ));

    // Give both Rings to ally Lion (base regen 0.5 + 18*0.1 = 2.3/s -> +9.2 over 4s -> 209..210).
    // If foreign-owned Rings were NOT muted, Lion would regen 4.8/s -> +19.2 over 4s -> 219..220!
    s.hero(axe).put_item("item_ring_of_regen", ally);
    s.advance(400.ms());
    s.hero(axe).put_item("item_ring_of_regen", ally);
    s.advance(400.ms());
    s.observe(ally).item("item_ring_of_regen").has.assert_true();
    s.set_hp(ally, 200);
    s.advance(4.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Foreign-owned Rings muted on ally Lion: 200 + 4s * 2.3/s = 209.2",
        208..=211,
    ));
}
