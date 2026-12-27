//! Tier 4 metadata, unobstructed tree-pathing, and Dormant Curio (+30% -> 130% STR DPS) tests
//! for Giant's Ring (`item_giants_ring`).

use dotaoss_proto::{Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item, neutral_tier_of,
};

#[test]
fn giants_ring_tier4_unobstructed_movement_and_dormant_curio_130pct_str_dps() {
    assert_eq!(neutral_tier_of("item_giants_ring"), Some(4));

    // Dormant Curio (+30% on `pct_str_damage_per_second = 100` -> 130% STR DPS):
    // Pudge L1 (25 STR) + 2x Heart (+80 STR) = 105 STR -> 105 * 1.30 = 136.5 DPS!
    // Against Lion L1 (27.375% MR): 136.5 * 0.72625 = 99.1 DPS -> over 2.0s = ~198 dmg!
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heart")
            .item("item_heart")
            .item("item_branches")
            .neutral_curio(
                4,
                "item_giants_ring",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(60)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.advance(2.s());
    s.observe_damage_since(m, foe)
        .by_item("item_giants_ring")
        .assert_in(Interval::data(
            "Giant's Ring + Dormant Curio (130% of 105 STR = 136.5 DPS -> ~198 over 2s)",
            165..=245,
        ));

    // Plant Iron Branch tree directly ahead at east(100) and walk straight through it!
    s.hero(pudge)
        .use_item_on("item_branches", arena_east(100))
        .until_cast();
    s.hero(pudge).move_to(arena_east(250));
    s.advance(1.2.s());
    s.observe(pudge).pos.assert_within(
        arena_east(250),
        Interval::data(
            "Giant's Ring walks unobstructed straight over planted tree",
            Fixed::ZERO..=Fixed::from_int(30),
        ),
    );
}
