//! What the client is told about Nyx Assassin: the reach of his abilities. `observe()` does not
//! see it, so every value below was read off live Dota 7029 (`GetEffectiveCastRange`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: the reach told of Impale leaves out the 400 Burrow adds: burrowed live 1150, \
            Rust 750"]
fn impale_reach_grows_by_400_while_burrowed() {
    let (mut s, [nyx, _]) = duel(
        Seat::rad(Hero::NYX_ASSASSIN)
            .level(7)
            .learn(Ab::NYX_IMPALE, 4)
            .scepter(),
        dire(Hero::SVEN, 600),
    );
    assert_eq!(s.view(nyx).ability_range(Ab::NYX_IMPALE), 750);
    s.hero(nyx).cast(Ab::BURROW).until_cast();
    s.advance(200.ms());
    assert_eq!(s.view(nyx).ability_range(Ab::NYX_IMPALE), 1150);
}

#[test]
#[ignore = "pv3 RED: Mind Flare told reach leaves out the 400 Burrow adds (live 7029: burrowed 1200; dotaoss: 800)"]
fn mind_flare_reach_grows_by_400_while_burrowed() {
    let (mut s, [nyx, _]) = duel(
        Seat::rad(Hero::NYX_ASSASSIN)
            .level(7)
            .learn(Ab::MIND_FLARE, 4)
            .scepter(),
        dire(Hero::SVEN, 600),
    );
    assert_eq!(s.view(nyx).ability_range(Ab::MIND_FLARE), 800);
    s.hero(nyx).cast(Ab::BURROW).until_cast();
    s.advance(200.ms());
    assert_eq!(s.view(nyx).ability_range(Ab::MIND_FLARE), 1200);
}

#[test]
fn burrow_is_hidden_without_scepter() {
    let (mut s, [nyx, _]) = duel(Seat::rad(Hero::NYX_ASSASSIN), dire(Hero::SVEN, 900));
    s.advance(200.ms());
    let bar: Vec<Ab> = s
        .view(nyx)
        .as_view()
        .abilities
        .iter()
        .filter(|a| a.visible())
        .map(|a| a.id)
        .collect();
    assert_eq!(
        bar,
        [
            Ab::NYX_IMPALE,
            Ab::MIND_FLARE,
            Ab::SPIKED_CARAPACE,
            Ab::VENDETTA,
        ]
    );
    s.hero(nyx).scepter();
    s.advance(200.ms());
    assert!(s.view(nyx).ability(Ab::BURROW).visible());
}
