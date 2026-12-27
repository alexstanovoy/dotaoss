//! Tier 3 metadata and Dormant Curio potency boost (+30% -> 390 magic block) tests for
//! Dandelion Amulet (`item_dandelion_amulet`).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, item, neutral_tier_of};

#[test]
fn dandelion_amulet_tier3_and_dormant_curio_amplifies_block_to_390() {
    assert_eq!(neutral_tier_of("item_dandelion_amulet"), Some(3));

    // Dormant Curio (+30% on `magic_block` `apply_curio_bonus = 1`): 300 * 1.30 = 390 pre-MR magic block!
    // Dagon 5 on Lion L1 (27.375% MR): (800 - 390) * 0.72625 = 297.76 (297..299)!
    let (mut s, [defender, caster]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heart")
            .neutral_curio(
                3,
                "item_dandelion_amulet",
                Some(item("item_enhancement_quickened")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_dagon_5"),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(caster)
        .use_item_on("item_dagon_5", defender)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m, defender)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Dandelion Amulet + Dormant Curio (+30% -> 390 pre-MR block): (800 - 390) * 0.72625 = 297.76",
            297..=299,
        ));
}
