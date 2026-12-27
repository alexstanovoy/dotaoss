//! What a client is told of Templar Assassin (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetEffectiveCastRange`
//! of the ability.

use dotaoss_core::{Laying, StatDelta, effect_stat};
use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, effect};

#[test]
#[ignore = "pv3 RED: the told reach of an ability is its first rank's at every rank (live: 1600/1800/2000; dotaoss: 1600 at each)"]
fn psionic_trap_told_reach_grows_with_its_rank() {
    // Live, `templar_assassin_psionic_trap`: 1600 / 1800 / 2000. dotaoss casts it that far and tells 1600 at every rank.
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN).level(18),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let told = [(); 3].map(|()| {
        s.hero(hero).learn(Ab::PSIONIC_TRAP, 1);
        s.advance(100.ms());
        s.view(hero).ability(Ab::PSIONIC_TRAP).range()
    });
    assert_eq!(told, [1600, 1800, 2000].map(Some));
}

/// The numbers the stock tooltips of these effects print come from `effect_stat`: a client has no
/// other place to read them from.
#[test]
#[ignore = "pv3 RED: effects whose tooltip prints a stat have no row that tells it (stock: 60; dotaoss: no row)"]
fn refraction_damage_tells_its_number() {
    // Stock `AbilityValues` at the last rank:
    //   Refraction: bonus_damage 60
    let expected = [(
        "modifier_templar_assassin_refraction_damage",
        StatDelta {
            damage: 60,
            ..StatDelta::ZERO
        },
    )];
    let told = expected.map(|(key, _)| {
        let laying = Laying::unbonused(3);
        (
            key,
            effect_stat(effect(key), &laying).map(|stat| stat.delta),
        )
    });
    assert_eq!(told, expected.map(|(key, delta)| (key, Some(delta))));
}
