//! What the client is told about Pangolier: his bar while he rolls and the reach of his casts.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Ticks};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn stop_takes_rolling_thunders_slot_while_he_rolls() {
    let (mut s, [pango]) = TestServer::arena([Seat::rad(HeroId::PANGOLIER)
        .level(12)
        .learn(Ab::GYROSHELL, 1)])
    .build();
    let bar = |s: &TestServer| -> Vec<Ab> {
        let hero = s.view(pango);
        let shown = hero.visible_abilities();
        shown.map(|a| a.id).collect()
    };
    let ending = |last| [Ab::SWASHBUCKLE, Ab::SHIELD_CRASH, Ab::LUCKY_SHOT, last];
    assert_eq!(bar(&s), ending(Ab::GYROSHELL));

    s.hero(pango).cast(Ab::GYROSHELL).until_cast();
    s.advance(500.ms());
    assert_eq!(bar(&s), ending(Ab::GYROSHELL_STOP));
}

#[test]
fn roll_up_tells_its_2_25_seconds() {
    let (mut s, [pango]) =
        TestServer::arena([Seat::rad(HeroId::PANGOLIER).level(12).shard()]).build();
    s.hero(pango).cast(Ab::ROLLUP).until_cast();
    s.advance(500.ms());
    assert!(s.view(pango).has_effect(Ef::ROLLUP));
    let total = s
        .view(pango)
        .effect(Ef::ROLLUP)
        .and_then(|e| e.time)
        .map(|t| t.total);
    // 2.25 s is 67.5 server ticks at 30 Hz, so the server lays 68 ticks (~2267 ms),
    // not the old dur + 2 (70 ticks = 2333 ms).
    assert_eq!(total, Some(Ticks::new(68)));
}

#[test]
fn swashbuckle_reach_grows_with_its_rank() {
    let (mut s, [pangolier]) = TestServer::arena([Seat::rad(HeroId::PANGOLIER).level(20)]).build();
    let mut told = Vec::new();
    for _ in 0..4 {
        s.hero(pangolier).learn(Ab::SWASHBUCKLE, 1);
        s.advance(100.ms());
        told.push(s.view(pangolier).ability(Ab::SWASHBUCKLE).range());
    }
    assert_eq!(told[0], Some(575), "rank 1 is told right");
    assert_eq!(told, [575, 650, 725, 800].map(Some));
}

/// Live Dota 7.42a (`GetDuration()`): R3 Rolling Thunder (`modifier_pangolier_gyroshell`) lasts
/// exactly 12.0s; dotaoss lays `dur + 2` ticks (12.067s).
#[test]
fn rolling_thunder_tells_its_12_second_duration() {
    let (mut s, [pango]) = TestServer::arena([Seat::rad(HeroId::PANGOLIER)
        .level(18)
        .learn(Ab::GYROSHELL, 3)])
    .build();
    s.hero(pango).cast(Ab::GYROSHELL).until_cast();
    s.advance(500.ms());
    assert!(s.view(pango).has_effect(Ef::GYROSHELL));
    assert_eq!(
        s.view(pango).effect_duration(Ef::GYROSHELL),
        Some(12_000.ms())
    );
}
