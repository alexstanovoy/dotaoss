//! Divergences found by the oracle lane (bota-oracle-fix), verified against live Dota 7.42a
//! (build 6997) through the VScript oracle with exact checks (rounding only), on terrain that is
//! clear in Dota. Dota runs: `wip/bota-oracle-fix/scratch/ctl3_ts1_b1.json`, `ctl3_ts10_b40.json`
//! (same result at timescale 1 and 10, one case per session and 40 per session).

use bota_proto::{AbilityId as Ab, HeroId, ItemId, Vec2};
use bota_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, fixed};

/// Storm Bolt (`AbilityCastRange` 600) on Pudge 900 away, Sven walking 325/30 per tick: Dota
/// casts 281.7 east of the start, 618.3 from Pudge (the first tick inside a reach between 618.3 and 629.2);
/// bota adds both hulls to the range and casts from 640 (260 east of the start), two ticks early.
#[test]
fn bota_bug_unit_target_cast_starts_from_too_far_away() {
    let (mut s, [sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(ARENA_WEST)
            .learn(Ab::STORM_BOLT, 1),
        Seat::dire(HeroId::PUDGE).at(arena_east(900)),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(sven).cast_on(Ab::STORM_BOLT, pudge).until_cast();
    s.observe(sven).pos.assert_near(
        Vec2 {
            x: ARENA_WEST.x + fixed!(281.667),
            y: ARENA_WEST.y,
        },
        // 26 steps of 325/30. Round only the vector arithmetic.
        fixed!(0.01),
    );
}

/// The same cast at a small-hull target (Phantom Lancer, `DOTA_HULL_SIZE_SMALL`, radius 8) tells
/// the target's hull from the caster's: the reach is 600 + 8, so Sven walks 27 steps of 325/30 to
/// 292.5 east of the start, 607.5 from Lancer (the caster's hull would stop him at 26 steps, both
/// hulls at 25). Derived from the rule the case above verifies; not yet run in Dota.
#[test]
fn unit_target_cast_reaches_to_a_small_targets_hull() {
    let (mut s, [sven, lancer]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(ARENA_WEST)
            .learn(Ab::STORM_BOLT, 1),
        Seat::dire(HeroId::PHANTOM_LANCER).at(arena_east(900)),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(sven).cast_on(Ab::STORM_BOLT, lancer).until_cast();
    s.observe(sven).pos.assert_near(
        Vec2 {
            x: ARENA_WEST.x + fixed!(292.5),
            y: ARENA_WEST.y,
        },
        // 27 steps of 325/30. Round only the vector arithmetic.
        fixed!(0.01),
    );
}

/// A Blink Dagger landing where a hero's hull overlaps closed ground: Dota puts the hero on the
/// nearest spot it fits (`FindClearSpaceForUnit`), bota keeps the aimed point. Aimed at
/// (8000, 5000), next to the cliff ring at (7808..8064, 4800..5056), Dota lands the hero at
/// (8032, 5024), where its clear-space search puts it (`wip/bota-oracle-fix/scratch/job1/
/// probe_fcs_old_arena.out`, `cat1_ts10_b40.json`); bota leaves the hero at the aim.
#[test]
fn bota_bug_blink_onto_a_cliff_edge_keeps_the_hull_overlapping_it() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE)
        .at(Vec2::from_ints(8400, 4384))
        .item(ItemId::BLINK_DAGGER)
        .passive()])
    .build();
    s.hero(axe)
        .use_item_on(ItemId::BLINK_DAGGER, Vec2::from_ints(8000, 5000))
        .until_cast();
    s.advance(100.ms());
    s.observe(axe)
        .pos
        .assert_near(Vec2::from_ints(8032, 5024), fixed!(0.01));
}

/// The same with a tree: aimed at (8250, 5000), 8 units above the tree at (8192, 4928) whose
/// GridNav square spans (8128..8256, 4864..4992). Dota resolves the overlap. bota leaves it at the aim,
/// overlapping the tree.
#[test]
fn bota_bug_blink_next_to_a_tree_keeps_the_hull_overlapping_it() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE)
        .at(Vec2::from_ints(8400, 4384))
        .item(ItemId::BLINK_DAGGER)
        .passive()])
    .build();
    s.hero(axe)
        .use_item_on(ItemId::BLINK_DAGGER, Vec2::from_ints(8250, 5000))
        .until_cast();
    s.advance(100.ms());
    // The nearest point on the blocked square must be outside the open
    // 24-unit hull. The search may select either adjacent clear cell.
    let landing = s.observe(axe).pos;
    landing.assert_outside(
        Vec2::from_ints(8250, 4992),
        fixed!(24) - bota_proto::Fixed::from_ratio(1, 65536),
    );
    landing.assert_near(Vec2::from_ints(8250, 5000), fixed!(64));
}
