//! What the client is told about Sand King: the reach of his abilities. `observe()` does not see
//! it, so every value below was read off live Dota 7029 (`GetEffectiveCastRange`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: Burrowstrike tells the reach of its first rank at every rank: live 550 / 625 / \
            700 / 775, Rust 550 / 550 / 550 / 550"]
fn burrowstrike_reach_follows_its_rank() {
    let reach = [1, 2, 3, 4].map(|rank| {
        let (s, [sand_king, _]) = duel(
            Seat::rad(Hero::SAND_KING)
                .level(7)
                .learn(Ab::BURROWSTRIKE, rank),
            dire(Hero::SVEN, 600),
        );
        s.view(sand_king).ability_range(Ab::BURROWSTRIKE)
    });
    assert_eq!(reach, [550, 625, 700, 775]);
}
