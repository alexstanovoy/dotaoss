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
