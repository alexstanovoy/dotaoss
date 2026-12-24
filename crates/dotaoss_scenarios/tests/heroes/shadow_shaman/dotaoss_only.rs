//! What the client is told about Shadow Shaman: the reach of his abilities. `observe()` does not
//! see it, so every value below was read off live Dota 7029 (`GetEffectiveCastRange`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: the reach told of Shackles leaves out the 150 its Scepter adds: live 600, \
            Rust 450"]
fn shackles_reach_grows_by_150_with_the_scepter() {
    let reach = |shaman: Seat| {
        let (s, [shaman, _]) = duel(
            shaman.level(7).learn(Ab::SHACKLES, 1),
            dire(Hero::SVEN, 600),
        );
        s.view(shaman).ability_range(Ab::SHACKLES)
    };
    assert_eq!(reach(Seat::rad(Hero::SHADOW_SHAMAN)), 450);
    assert_eq!(reach(Seat::rad(Hero::SHADOW_SHAMAN).scepter()), 600);
}
