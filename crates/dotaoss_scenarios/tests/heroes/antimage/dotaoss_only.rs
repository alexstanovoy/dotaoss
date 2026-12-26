//! What the client is told about Anti-Mage: the reach of his abilities and his ability bar.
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
#[ignore = "pv3 RED: Blink tells no reach: live 875 / 950 / 1025 / 1100, Rust 0 / 0 / 0 / 0"]
fn blink_reach_is_its_distance_at_each_rank() {
    // Control: the reach of Mana Void is told.
    let reach = |ability: Ab, rank: u8| {
        let (s, [am, _]) = duel(
            Seat::rad(Hero::ANTIMAGE).level(12).learn(ability, rank),
            dire(Hero::SVEN, 600),
        );
        s.view(am).ability_range(ability)
    };
    assert_eq!(reach(Ab::MANA_VOID, 1), 600);
    assert_eq!(
        [1, 2, 3, 4].map(|rank| reach(Ab::ANTIMAGE_BLINK, rank)),
        [875, 950, 1025, 1100]
    );
}

#[test]
#[ignore = "pv3 RED: the reach told of an ability leaves out the cast range of its owner's items: \
            with Aether Lens live 800, Rust 600"]
fn aether_lens_adds_200_to_the_reach_of_mana_void() {
    let reach = |am: Seat| {
        let (s, [am, _]) = duel(am.level(12).learn(Ab::MANA_VOID, 1), dire(Hero::SVEN, 1200));
        s.view(am).ability_range(Ab::MANA_VOID)
    };
    assert_eq!(reach(Seat::rad(Hero::ANTIMAGE)), 600);
    assert_eq!(
        reach(Seat::rad(Hero::ANTIMAGE).item("item_aether_lens")),
        800
    );
}

#[test]
#[ignore = "pv3 RED: Persecutor is told as hidden: live antimage_persectur stands before \
            antimage_mana_void, Rust leaves it out"]
fn persecutor_stands_before_mana_void_on_the_bar() {
    let (s, [am, _]) = duel(Seat::rad(Hero::ANTIMAGE), dire(Hero::SVEN, 600));
    assert_eq!(
        bar(&s, am),
        [
            "antimage_mana_break",
            "antimage_blink",
            "antimage_counterspell",
            "antimage_persectur",
            "antimage_mana_void",
        ]
    );
}
