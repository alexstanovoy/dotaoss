//! What the client is told about Phantom Assassin: the reach of her abilities and the numbers of
//! her effects. `observe()` does not see them, so every value below was read off live Dota 7029
//! (`GetEffectiveCastRange`, and the move and attack speed the modifiers give).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

fn reach(ability: Ab) -> [i32; 4] {
    [1, 2, 3, 4].map(|rank| {
        let (s, [pa, _]) = duel(
            Seat::rad(Hero::PHANTOM_ASSASSIN)
                .level(7)
                .learn(ability, rank),
            dire(Hero::SVEN, 600),
        );
        s.view(pa).ability_range(ability)
    })
}

#[test]
#[ignore = "pv3 RED: Stifling Dagger tells the reach of its first rank at every rank: live 700 / \
            850 / 1000 / 1150, Rust 700 / 700 / 700 / 700"]
fn stifling_dagger_reach_follows_its_rank() {
    assert_eq!(reach(Ab::STIFLING_DAGGER), [700, 850, 1000, 1150]);
}

#[test]
#[ignore = "pv3 RED: Phantom Strike tells the reach of its first rank at every rank: live 650 / \
            750 / 850 / 950, Rust 650 / 650 / 650 / 650"]
fn phantom_strike_reach_follows_its_rank() {
    assert_eq!(reach(Ab::PHANTOM_STRIKE), [650, 750, 850, 950]);
}

#[test]
fn stifling_dagger_slow_tells_its_50_percent() {
    // Control: the slow of Life Break is told the same way.
    let slow =
        |effect| effect_stat(effect, &Laying::unbonused(0)).map(|stat| stat.delta.move_speed_bp);
    assert_eq!(slow(Ef::HUSKAR_LIFE_BREAK_SLOW), Some(-6000));
    assert_eq!(slow(Ef::STIFLING_DAGGER_SLOW), Some(-5000));
}

#[test]
fn phantom_strike_buff_tells_its_attack_speed_at_each_rank() {
    let attack_speed = [0, 1, 2, 3].map(|rank| {
        effect_stat(Ef::PHANTOM_STRIKE, &Laying::unbonused(rank))
            .map(|stat| Fixed::from_int(i32::from(stat.delta.attack_speed)) + stat.attack_speed)
    });
    assert_eq!(
        attack_speed,
        [75, 100, 125, 150].map(|speed| Some(Fixed::from_int(speed)))
    );
}
#[test]
fn phantom_assassin_ability_bar_order_and_fan_of_knives_visibility() {
    // Live Dota 7029 (`GetAbilityByIndex` + `IsHidden`):
    // - Base (no Scepter): [Stifling Dagger, Phantom Strike, Blur, Immaterial, Coup de Grace];
    //   Fan of Knives is hidden in slot 3.
    // - With Scepter: Fan of Knives becomes visible in slot 3 before Immaterial and Coup de Grace.
    let (mut s, [pa]) = TestServer::arena([Seat::rad(Hero::PHANTOM_ASSASSIN).level(1)]).build();
    let bar = |s: &TestServer| -> Vec<Ab> {
        s.view(pa)
            .abilities
            .iter()
            .filter(|a| a.visible())
            .map(|a| a.id)
            .collect()
    };
    assert_eq!(
        bar(&s),
        [
            Ab::STIFLING_DAGGER,
            Ab::PHANTOM_STRIKE,
            Ab::BLUR,
            Ab::IMMATERIAL,
            Ab::COUP_DE_GRACE,
        ]
    );
    s.hero(pa).scepter();
    s.advance(100.ms());
    assert_eq!(
        bar(&s),
        [
            Ab::STIFLING_DAGGER,
            Ab::PHANTOM_STRIKE,
            Ab::BLUR,
            Ab::FAN_OF_KNIVES,
            Ab::IMMATERIAL,
            Ab::COUP_DE_GRACE,
        ]
    );
}
