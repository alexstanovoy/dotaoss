//! What a client is told of Winter Wyvern (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetEffectiveCastRange`
//! of the ability.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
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
        s.view(hero).ability(Ab::COLD_EMBRACE).range()
    });
    assert_eq!(told, [850, 900, 950, 1000].map(Some));
}

/// Live Dota 7.42a (`GetDuration()`): `modifier_winter_wyvern_winters_curse` on a taunted enemy
/// ally reports the full curse duration (3.5s with 1 nearby enemy hero), matching the primary's
/// aura duration; dotaoss lays a 3-tick (0.1s) refreshed aura modifier.
#[test]
#[ignore = "pv3 RED: Winter's Curse taunt tells a 0.1s (3-tick) duration instead of the full 3.5s curse duration (live: 3500ms; dotaoss: 100ms)"]
fn winters_curse_taunt_tells_the_full_curse_duration() {
    use dotaoss_proto::EffectId as Ef;

    let (mut s, [hero, primary, taunted]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN)
            .level(18)
            .learn(Ab::WINTERS_CURSE, 3),
        Seat::dire(HeroId::LINA).east(450),
        Seat::dire(HeroId::LINA).east(570),
    ])
    .passive()
    .with_spectator()
    .build();
    s.advance(100.ms());

    s.hero(hero)
        .cast_on(Ab::WINTERS_CURSE, primary)
        .until_cast();
    s.advance(100.ms());
    // Control: primary aura reports 3.5s (2.0s base + 1.5s for 1 nearby hero).
    assert_eq!(
        s.view(primary).effect_duration(Ef::WINTERS_CURSE_AURA),
        Some(3500.ms())
    );
    assert_eq!(
        s.view(taunted).effect_duration(Ef::WINTERS_CURSE_TAUNT),
        Some(3500.ms())
    );
}
