//! What the client is told about Huskar: the reach of his abilities and his ability bar.
//! `observe()` does not see them, so every value below was read off live Dota 7029
//! (`GetEffectiveCastRange`, `GetAbilityByIndex` + `IsHidden`).

use dotaoss_scenarios::helpers::prelude::*;

/// The buttons on the bar, left to right.
fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    let shown = s.view(hero).visible_abilities();
    shown.filter_map(|button| button.id.key()).collect()
}

#[test]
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

/// The wait of a cauterizing Huskar is told by the name Dota has for it, the one its tooltip and
/// icon go by.
#[test]
#[ignore = "pv3 RED: the Cauterize wait is told as modifier_huskar_berserkers_blood_shard, a name Dota has not"]
fn cauterize_wait_goes_by_its_dota_name() {
    let (mut s, [huskar, _]) = duel(
        Seat::rad(Hero::HUSKAR)
            .level(10)
            .learn(Ab::BERSERKERS_BLOOD, 4)
            .shard(),
        dire(Hero::SVEN, 600),
    );
    s.hero(huskar).cast(Ab::BERSERKERS_BLOOD).until_cast();
    s.advance(100.ms());
    let keys: Vec<&'static str> = s
        .view(huskar)
        .effects
        .iter()
        .filter_map(|row| row.id.key())
        .collect();
    assert!(
        keys.contains(&"modifier_huskar_cauterize_delay"),
        "expected modifier_huskar_cauterize_delay on Huskar, got {keys:?}"
    );
}
