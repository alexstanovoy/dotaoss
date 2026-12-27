//! What the client is told of Dark Willow beside live Dota 7.42a build 7029: a view is no
//! `observe()` property, so each expected value here was read off live build 7029 and is quoted.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

fn bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    s.view(seat)
        .abilities
        .iter()
        .filter(|button| button.visible())
        .map(|button| button.id)
        .collect()
}

#[test]
fn dark_willow_visible_ability_bar_matches_live_dota() {
    // Live Dota 7029 (`GetAbilityByIndex` non-hidden):
    // 0:dark_willow_bramble_maze, 1:dark_willow_shadow_realm, 2:dark_willow_cursed_crown,
    // 3:dark_willow_bedlam, 4:dark_willow_pixie_dust, 5:dark_willow_terrorize.
    let (mut s, [dw, _]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW).level(18),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    assert_eq!(
        bar(&s, dw),
        vec![
            Ab::BRAMBLE_MAZE,
            Ab::SHADOW_REALM,
            Ab::CURSED_CROWN,
            Ab::BEDLAM,
            Ab::PIXIE_DUST,
            Ab::TERRORIZE,
        ]
    );
}
