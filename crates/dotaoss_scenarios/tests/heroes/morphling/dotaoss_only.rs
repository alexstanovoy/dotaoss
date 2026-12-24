//! What a player sees of Morphling's ability bar, as `GetAbilityByIndex` and `IsHidden` list it on
//! Dota 7.42a build 7029.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_testkit::{Seat, TestServer};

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
