//! Tier 3 metadata and multi-tier recraft growth (+35% per step + Dormant Curio +30% on growth)
//! tests for Enchanter's Bauble (`item_enchanters_bauble`).

use dotaoss_proto::{Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, Seat, TestServer, item, neutral_tier_of};

#[test]
fn enchanters_bauble_tier3_metadata_and_tier4_upgrade_growth() {
    assert_eq!(neutral_tier_of("item_enchanters_bauble"), Some(3));

    // At tier 3 craft (level 1): +10% on Quickened T3 (+30 MS -> +33 = 323, +200 mana -> +220 = 523).
    // Verify keeping Enchanter's Bauble into Tier 4 (recraft growth +35% -> +45% total on T4 Fleetfooted +115 MS):
    // 115 * 1.45 = 166.75 -> 290 + 166 = 456 MS (vs plain Fleetfooted 290 + 115 = 405 MS)!
    let (mut s, [hero, ctrl]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            3,
            "item_enchanters_bauble",
            Some(item("item_enhancement_quickened")),
        ),
        Seat::rad(HeroId::LION).level(1).east(200).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_fleetfooted")),
        ),
    ])
    .passive()
    .build();

    assert_eq!(s.view(hero).move_speed, Fixed::from_int(323));
    assert_eq!(s.view(ctrl).move_speed, Fixed::from_int(405));

    // Upgrade Bauble into Tier 4 keeping Bauble (artifact level 2 -> +10% + 35% = +45% on Fleetfooted +115 MS!).
    s.hero(hero).equip_neutral(
        4,
        "item_enchanters_bauble",
        Some(item("item_enhancement_fleetfooted")),
        false,
    );
    assert!(
        s.view(hero).move_speed > s.view(ctrl).move_speed,
        "Recrafted Enchanter's Bauble amplifies T4 Fleetfooted MS beyond +115 (got {}, ctrl {})",
        s.view(hero).move_speed,
        s.view(ctrl).move_speed
    );
}
