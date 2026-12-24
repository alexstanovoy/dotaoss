//! What Queen of Pain's client is told, read off live Dota 7.42a (build 7029) with `GetAbilityByIndex` +
//! `IsHidden`.

use dotaoss_proto::{AbilityId as Ab, ForcedPhase, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

/// The script marks the innate `DOTA_ABILITY_BEHAVIOR_INNATE_UI` and does not hide it, like Smoldering
/// Resin, Dragon Blood or Galvanized, which the view tells as shown. Where the HUD then draws it, among
/// the buttons or in the badge of the innate, is the client's business.
#[test]
#[ignore = "pv3 RED: Succubus is told as hidden: live's IsHidden is false for five slots, dotaoss shows the four without it"]
fn succubus_is_not_told_as_a_hidden_slot() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    let bar: Vec<Ab> = s
        .view(hero)
        .as_view()
        .abilities
        .iter()
        .filter(|a| a.visible)
        .map(|a| a.id)
        .collect();
    assert_eq!(
        bar,
        [
            Ab::SHADOW_STRIKE,
            Ab::QOP_BLINK,
            Ab::SCREAM_OF_PAIN,
            Ab::SUCCUBUS,
            Ab::SONIC_WAVE
        ]
    );
}

/// Live's `modifier_queenofpain_sonic_wave_knockback` is a motion of 1.4 s.
#[test]
#[ignore = "pv3 RED: the view tells nothing of Sonic Wave's push: live moves Pudge 350 units in 1.4 s as a forced motion, dotaoss moves him the same and tells none"]
fn sonic_wave_push_is_told_as_forced() {
    let (mut s, [qop, pudge]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(6)
            .learn(Ab::SONIC_WAVE, 1),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.advance(800.ms());
    // Control: he is on his way.
    assert!(s.view(pudge).pos.x > arena_east(400).x);
    let forced = s.view(pudge).as_view().forced;
    assert_eq!(
        forced.map(|f| (f.ability, f.phase)),
        Some((Ab::SONIC_WAVE, ForcedPhase::Pushed))
    );
}
