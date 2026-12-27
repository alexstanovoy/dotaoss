//! What the client is told of Batrider beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each expected value here was read off live build 7029 and is quoted where compared.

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
fn batrider_visible_ability_bar_matches_live_dota() {
    // Live Dota 7029 (`GetAbilityByIndex` non-hidden):
    // 0:batrider_sticky_napalm, 1:batrider_flamebreak, 2:batrider_firefly,
    // (3:batrider_sticky_napalm_application_damage hidden), 4:batrider_smoldering_resin,
    // 5:batrider_flaming_lasso.
    let (mut s, [bat, _]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER).level(18),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    assert_eq!(
        bar(&s, bat),
        vec![
            Ab::STICKY_NAPALM,
            Ab::FLAMEBREAK,
            Ab::FIREFLY,
            Ab::SMOLDERING_RESIN,
            Ab::FLAMING_LASSO,
        ]
    );
}
