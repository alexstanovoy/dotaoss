//! What the client is told about Huskar: the reach of his abilities and his ability bar.
//! `observe()` does not see them, so every value below was read off live Dota 7029
//! (`GetEffectiveCastRange`, `GetAbilityByIndex` + `IsHidden`).

use dotaoss_scenarios::helpers::prelude::*;

/// The buttons on the bar, left to right.
fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    let view = s.view(hero).as_view();
    let shown = view.abilities.iter().filter(|button| button.visible());
    shown.filter_map(|button| button.id.key()).collect()
}

#[test]
#[ignore = "pv3 RED: the reach told of Life Break leaves out the 250 its Scepter adds: live 800, \
            Rust 550"]
fn life_break_reach_grows_by_250_with_the_scepter() {
    let reach = |huskar: Seat| {
        let (s, [huskar, _]) = duel(
            huskar.level(6).learn(Ab::LIFE_BREAK, 1),
            dire(Hero::SVEN, 600),
        );
        s.view(huskar).ability_range(Ab::LIFE_BREAK)
    };
    assert_eq!(reach(Seat::rad(Hero::HUSKAR)), 550);
    assert_eq!(reach(Seat::rad(Hero::HUSKAR).scepter()), 800);
}

#[test]
#[ignore = "pv3 RED: Blood Magic stands last on the bar: live huskar_blood_magic before \
            huskar_life_break, Rust after it"]
fn blood_magic_stands_before_life_break_on_the_bar() {
    let (s, [huskar, _]) = duel(Seat::rad(Hero::HUSKAR), dire(Hero::SVEN, 600));
    assert_eq!(
        bar(&s, huskar),
        [
            "huskar_inner_fire",
            "huskar_burning_spear",
            "huskar_berserkers_blood",
            "huskar_blood_magic",
            "huskar_life_break",
        ]
    );
}
