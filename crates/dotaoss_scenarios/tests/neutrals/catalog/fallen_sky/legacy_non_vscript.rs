//! Tier 4 metadata and Dormant Curio potency boost (+30% on 150 impact -> 195, 60 burn -> 78 DPS)
//! tests for Fallen Sky (`item_fallen_sky`).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item, neutral_tier_of,
};

#[test]
fn fallen_sky_tier4_and_dormant_curio_amplifies_impact_damage() {
    assert_eq!(neutral_tier_of("item_fallen_sky"), Some(4));

    // Dormant Curio (+30% on `impact_damage_units = 150`): 195 * 0.72625 = 141.62 (141..143)!
    let (mut s, [caster, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .neutral_curio(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_heart"),
    ])
    .passive()
    .build();

    s.advance(3.5.s());
    let m = s.checkpoint();
    s.hero(caster).use_neutral_on(arena_east(350)).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m, foe)
        .by_item("item_fallen_sky")
        .assert_in(Interval::data(
            "Fallen Sky + Dormant Curio (+30% -> 195 raw): 195 * 0.72625 = 141.6",
            141..=143,
        ));
}
