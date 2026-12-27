//! What a player sees of Morphling's ability bar, as `GetAbilityByIndex` and `IsHidden` list it on
//! Dota 7.42a build 7029.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: the bar of a morphed Morphling leaves out the spells his victim has not learned, where Dota shows them unlearned (live act 4 spells; dotaoss 3 spells)"]
fn morphed_bar_shows_the_spells_the_victim_has_not_learned() {
    // Dota 7029, on a Razor without Static Link: plasma field at 2, static link at 0, storm surge
    // at 1, then the toggle. (The innate it lists between them has its own place in the HUD.)
    let (mut s, [morph, razor]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).level(20).learn(Ab::MORPH, 3),
        Seat::dire(HeroId::RAZOR)
            .east(500)
            .level(20)
            .skills(&[(Ab::PLASMA_FIELD, 2), (Ab::STORM_SURGE, 1)]),
    ])
    .passive()
    .build();
    s.hero(morph)
        .cast_on(Ab::MORPH, razor)
        .until_effect(morph, Ef::MORPH);
    let view = s.view(morph);
    // Control: what the victim has learned is there at its rank.
    assert_eq!(
        [Ab::PLASMA_FIELD, Ab::STORM_SURGE].map(|spell| view.ability_level(spell)),
        [Some(2), Some(1)]
    );
    let mut bar = view.ability_bar();
    bar.retain(|&spell| spell != Ab::EMPTY);
    assert_eq!(
        bar,
        [
            Ab::PLASMA_FIELD,
            Ab::STATIC_LINK,
            Ab::STORM_SURGE,
            Ab::MORPH_REPLICATE,
        ]
    );
}

#[test]
#[ignore = "pv3 RED: ability_view omits cast_range_bonus so Morphling's told Adaptive Strike range misses Ebb and Flow strength (live act 604/614; dotaoss 600/600)"]
fn morphling_told_cast_range_includes_ebb_and_flow_strength() {
    // Live Dota 7029 (`GetEffectiveCastRange`): Adaptive Strike R1 base 600 + floor(0.25 * STR).
    // At L1 (STR 16 -> +4): 604; with Heart (+40 STR -> 56 -> +14): 614.
    let (mut s, [morph]) = TestServer::arena([Seat::rad(HeroId::MORPHLING)
        .level(1)
        .learn(Ab::ADAPTIVE_STRIKE, 1)])
    .build();
    s.advance(100.ms());

    // Control: at rank 1, Adaptive Strike's told reach is at least its bare KV 600.
    assert!(s.view(morph).ability(Ab::ADAPTIVE_STRIKE).range() >= Some(600));
    assert_eq!(
        s.view(morph).ability(Ab::ADAPTIVE_STRIKE).range(),
        Some(604)
    );

    s.hero(morph).item("item_heart");
    s.advance(100.ms());
    assert_eq!(
        s.view(morph).ability(Ab::ADAPTIVE_STRIKE).range(),
        Some(614)
    );
}

#[test]
#[ignore = "pv3 RED: forced_view omits Morphling's active waveforms so UnitView.forced stays None during Waveform (live IsCurrentlyHorizontalMotionControlled true; dotaoss None)"]
fn waveform_tells_morphlings_forced_motion() {
    // Live Dota 7029: during Waveform, `IsCurrentlyHorizontalMotionControlled()` is true.
    let (mut s, [morph, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(10)
            .learn(Ab::WAVEFORM, 4),
        Seat::dire(HeroId::SVEN).east(1500),
    ])
    .passive()
    .with_spectator()
    .build();
    let start = s.view(morph).pos;
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, arena_east(850))
        .until_cast();
    s.advance(200.ms());
    // Control: Morphling is invulnerable and traveling along the wave.
    s.observe(morph).invulnerable.assert_true();
    assert!(s.view(morph).dist_to(start) > 100.0);
    assert!(
        s.view(morph).forced.is_some(),
        "Waveform motion must populate UnitView.forced"
    );
}
