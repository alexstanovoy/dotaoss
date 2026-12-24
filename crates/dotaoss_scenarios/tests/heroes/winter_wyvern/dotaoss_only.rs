//! What a client is told of Winter Wyvern (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetEffectiveCastRange`
//! of the ability.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the told reach of an ability is its first rank's at every rank (live: 850/900/950/1000; dotaoss: 850 at each)"]
fn cold_embrace_told_reach_grows_with_its_rank() {
    // Live, `winter_wyvern_cold_embrace`: 850 / 900 / 950 / 1000. dotaoss casts it that far and tells 850 at every rank.
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN).level(18),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let told = [(); 4].map(|()| {
        s.hero(hero).learn(Ab::COLD_EMBRACE, 1);
        s.advance(100.ms());
        s.view(hero).ability(Ab::COLD_EMBRACE).range
    });
    assert_eq!(told, [850, 900, 950, 1000].map(Some));
}
