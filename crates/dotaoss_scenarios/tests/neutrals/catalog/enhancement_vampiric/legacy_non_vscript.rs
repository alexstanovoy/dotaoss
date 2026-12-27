//! Tier 4 global Madstone offer-pool and +300 bonus night vision (`.with_fog()`) tests for
//! Vampiric (`item_enhancement_vampiric`).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, item};

#[test]
fn enhancement_vampiric_offered_globally_in_tier4_and_grants_300_night_vision() {
    // 1. Offered globally in Tier 4.
    let (mut s, [rad, _dire]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::LION)])
            .at_game_time(51 * 60)
            .seed(42)
            .build();
    s.hero(rad).madstone(40);
    for _ in 0..3 {
        let _ = s.session(rad).my_neutral_offer().expect("neutral offer");
        s.hero(rad).craft_neutral(0, 0);
    }
    let (_, _, enchs) = s.session(rad).my_neutral_offer().expect("T4 offer");
    assert!(
        enchs
            .iter()
            .any(|e| e.item == item("item_enhancement_vampiric"))
    );

    // 2. +300 night vision: Lion base night vision is 800u -> with Vampiric = 1100u!
    //    At night (game time 6:00 = 360s), Vampiric Lion sees enemy at 950u while Fleetfooted control cannot!
    let (mut s_vamp, [vamp, foe_v]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_vampiric")),
        ),
        Seat::dire(HeroId::LION).level(1).east(950),
    ])
    .with_fog()
    .at_game_time(6 * 60)
    .passive()
    .build();
    s_vamp.advance(100.ms());
    assert!(
        s_vamp.can_see(vamp, foe_v),
        "Vampiric (+300 night vision -> 1100u) sees enemy at 950u during night"
    );

    let (mut s_ctrl, [ctrl, foe_c]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::LION).level(1).east(950),
    ])
    .with_fog()
    .at_game_time(6 * 60)
    .passive()
    .build();
    s_ctrl.advance(100.ms());
    assert!(
        !s_ctrl.can_see(ctrl, foe_c),
        "Control Lion (800u night vision) cannot see enemy at 950u during night"
    );
}
