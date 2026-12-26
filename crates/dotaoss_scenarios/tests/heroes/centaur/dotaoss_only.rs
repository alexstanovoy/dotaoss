//! What the client is told about Centaur Warrunner: his ability bar. `observe()` does not see it,
//! so every list below was read off live Dota 7029 (`GetAbilityByIndex` + `IsHidden`).

use dotaoss_scenarios::helpers::prelude::*;

/// The buttons on the bar, left to right.
fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    let view = s.view(hero).as_view();
    let shown = view.abilities.iter().filter(|button| button.visible());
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

#[test]
#[ignore = "pv3 RED: Work Horse and Mount put invented effect names on Centaur and his passenger: \
            live Dota 7029 puts modifier_centaur_hitched_into_cart on Centaur and \
            modifier_centaur_mounted on the ally, dotaoss puts modifier_centaur_work_horse and \
            modifier_centaur_cart"]
fn work_horse_and_mount_effects_go_by_their_dota_names() {
    let (mut s, [centaur, ally, _foe]) = arena_of([
        Seat::rad(Hero::CENTAUR)
            .level(6)
            .learn(Ab::STAMPEDE, 1)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SVEN).east(150).held().no_auto_attack(),
        dire(Hero::PUDGE, 1500).held().no_auto_attack(),
    ]);
    s.advance(100.ms());
    s.hero(centaur).cast(Ab::WORK_HORSE).until_cast();
    s.hero(centaur)
        .cast_on(Ab::CENTAUR_MOUNT, ally)
        .until_cast();
    s.advance(700.ms());
    let cent_keys: Vec<&'static str> = s
        .view(centaur)
        .effects
        .iter()
        .filter_map(|e| e.id.key())
        .collect();
    let ally_keys: Vec<&'static str> = s
        .view(ally)
        .effects
        .iter()
        .filter_map(|e| e.id.key())
        .collect();
    assert!(
        cent_keys.contains(&"modifier_centaur_hitched_into_cart"),
        "expected modifier_centaur_hitched_into_cart on Centaur, got {cent_keys:?}"
    );
    assert!(
        ally_keys.contains(&"modifier_centaur_mounted"),
        "expected modifier_centaur_mounted on passenger, got {ally_keys:?}"
    );
}

#[test]
#[ignore = "pv3 RED: Double Edge and Mount told reach omit Aether Lens: live Dota 7029 reads \
            375 and 400 (175 + 200 and 200 + 200), dotaoss reads 175 and 200"]
fn double_edge_and_mount_reach_include_an_aether_lens() {
    let reach = |cent: Seat, ability: Ab| {
        let (s, [cent, _]) = duel(
            cent.level(7).learn(Ab::DOUBLE_EDGE, 4).scepter(),
            dire(Hero::SVEN, 900),
        );
        s.view(cent).ability_range(ability)
    };
    assert_eq!(reach(Seat::rad(Hero::CENTAUR), Ab::DOUBLE_EDGE), 175);
    assert_eq!(
        reach(
            Seat::rad(Hero::CENTAUR).item("item_aether_lens"),
            Ab::DOUBLE_EDGE,
        ),
        375
    );
    assert_eq!(
        reach(
            Seat::rad(Hero::CENTAUR).item("item_aether_lens"),
            Ab::CENTAUR_MOUNT,
        ),
        400
    );
}
