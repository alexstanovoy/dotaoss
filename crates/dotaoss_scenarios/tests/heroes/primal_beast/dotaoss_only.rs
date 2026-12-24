//! What the client is told about Primal Beast: his ability bar. `observe()` does not see it, so
//! every list below was read off live Dota 7029 (`GetAbilityByIndex` + `IsHidden`).

use dotaoss_scenarios::helpers::prelude::*;

/// The buttons on the bar, left to right.
fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    let view = s.view(hero).as_view();
    let shown = view.abilities.iter().filter(|button| button.visible);
    shown.filter_map(|button| button.id.key()).collect()
}

fn onslaught_wound_up() -> (TestServer, SeatHandle) {
    let (mut s, [beast, _]) = arena_of([
        Seat::rad(Hero::PRIMAL_BEAST)
            .level(10)
            .learn(Ab::ONSLAUGHT, 4)
            .held()
            .no_auto_attack(),
        dire(Hero::PUDGE, 1600).held().no_auto_attack(),
    ]);
    s.hero(beast).cast_on(Ab::ONSLAUGHT, arena_east(1800));
    s.advance(1.s());
    (s, beast)
}

#[test]
#[ignore = "pv3 RED: while Onslaught winds up the bar shows it and, further on, its release: live \
            primal_beast_onslaught_release stands in the first place instead of \
            primal_beast_onslaught, Rust shows both"]
fn onslaught_release_takes_the_place_of_onslaught_while_it_winds_up() {
    let (s, beast) = onslaught_wound_up();
    assert_eq!(
        bar(&s, beast),
        [
            "primal_beast_onslaught_release",
            "primal_beast_trample",
            "primal_beast_uproar",
            "primal_beast_pulverize",
            "primal_beast_colossal",
        ]
    );
}

#[test]
#[ignore = "pv3 RED: the release stays on the bar during the rush: live only \
            primal_beast_onslaught, Rust primal_beast_onslaught and primal_beast_onslaught_release"]
fn onslaught_release_leaves_the_bar_as_the_rush_starts() {
    let (mut s, beast) = onslaught_wound_up();
    s.hero(beast).cast(Ab::ONSLAUGHT_RELEASE);
    s.advance(100.ms());
    assert_eq!(
        bar(&s, beast),
        [
            "primal_beast_onslaught",
            "primal_beast_trample",
            "primal_beast_uproar",
            "primal_beast_pulverize",
            "primal_beast_colossal",
        ]
    );
}
