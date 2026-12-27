//! Non-VScript Tier 4 crafting, Dormant Curio blink-range scaling (`200..600` -> `260..780`),
//! and consecutive random offset tests for Flicker (`item_flicker`).
//!
//! `dotaoss_testkit` VScript gaps: Dormant Curio `curio_boost` setup and Tier 4 crafting metadata.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, dist_units, item};

#[test]
fn flicker_tier4_curio_range_260_to_780_and_fresh_random_offsets() {
    assert_eq!(
        dotaoss_core::neutral_artifact_tier(item("item_flicker")),
        Some(4)
    );

    let (mut s, [rad, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral_curio(
            4,
            "item_flicker",
            Some(item("item_enhancement_vampiric")),
        ),
        Seat::dire(HeroId::TIDEHUNTER).east(1800),
    ])
    .seed(7)
    .passive()
    .build();

    let mut offsets = Vec::new();
    let mut saw_above_600 = false;
    for _ in 0..12 {
        s.hero(rad).at(ARENA_WEST).refresh_hero(true, true).stop();
        s.advance(100.ms());
        let home = s.view(rad).pos;
        s.hero(rad).use_neutral().until_cast();
        let delta = s.view(rad).pos - home;
        let dist = dist_units(home, s.view(rad).pos);
        // Curio (+30%): min_range 260, max_range 780!
        assert!(
            (255..=785).contains(&dist),
            "Curio Flicker distance out of 260..780: dist={dist}"
        );
        if dist > 600 {
            saw_above_600 = true;
        }
        offsets.push(delta);
    }
    assert!(
        saw_above_600,
        "Curio Flicker should roll > 600 u within 12 casts"
    );
    assert_ne!(offsets[0], offsets[1]);
}
