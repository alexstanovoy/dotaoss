//! What the client is told about Centaur Warrunner: his ability bar. `observe()` does not see it,
//! so every list below was read off live Dota 7029 (`GetAbilityByIndex` + `IsHidden`).

use dotaoss_scenarios::helpers::prelude::*;

/// The buttons on the bar, left to right.
fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    let view = s.view(hero).as_view();
    let shown = view.abilities.iter().filter(|button| button.visible);
    shown.filter_map(|button| button.id.key()).collect()
}

#[test]
#[ignore = "pv3 RED: with the cart hitched up the bar shows Work Horse and Mount: live \
            centaur_mount stands in the place of centaur_work_horse, Rust shows both"]
fn mount_takes_the_place_of_work_horse_while_the_cart_is_hitched_up() {
    let (mut s, [centaur, _]) = arena_of([
        Seat::rad(Hero::CENTAUR)
            .level(20)
            .learn(Ab::STAMPEDE, 3)
            .scepter()
            .held()
            .no_auto_attack(),
        dire(Hero::PUDGE, 1500).held().no_auto_attack(),
    ]);
    s.advance(100.ms());
    assert_eq!(
        bar(&s, centaur),
        [
            "centaur_hoof_stomp",
            "centaur_double_edge",
            "centaur_return",
            "centaur_work_horse",
            "centaur_stampede",
            "centaur_horsepower",
        ]
    );
    s.hero(centaur).cast(Ab::WORK_HORSE).until_cast();
    s.advance(100.ms());
    assert_eq!(
        bar(&s, centaur),
        [
            "centaur_hoof_stomp",
            "centaur_double_edge",
            "centaur_return",
            "centaur_mount",
            "centaur_stampede",
            "centaur_horsepower",
        ]
    );
}
