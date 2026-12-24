//! What the client is told about Grimstroke: the reach of his abilities. `observe()` does not see
//! it, so every value below was read off live Dota 7029 (`GetEffectiveCastRange`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: Ink Swell tells the reach of its first rank at every rank: live 650 / 700 / \
            750 / 800, Rust 650 / 650 / 650 / 650"]
fn ink_swell_reach_follows_its_rank() {
    let reach = [1, 2, 3, 4].map(|rank| {
        let (s, [grim, _]) = duel(
            Seat::rad(Hero::GRIMSTROKE)
                .level(7)
                .learn(Ab::INK_SWELL, rank),
            dire(Hero::SVEN, 600),
        );
        s.view(grim).ability_range(Ab::INK_SWELL)
    });
    assert_eq!(reach, [650, 700, 750, 800]);
}
