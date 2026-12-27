//! What the client is told of Enigma beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

/// Axe at 450, a second into the pull of a Black Hole at 275.
fn drawn_in() -> (TestServer, SeatHandle) {
    let (mut s, [enigma, axe]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).level(12).learn(Ab::BLACK_HOLE, 2),
        Seat::dire(HeroId::AXE).east(450),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    // Control: nothing moves him yet.
    assert!(s.view(axe).forced.is_none(), "standing");
    s.hero(enigma)
        .cast_on(Ab::BLACK_HOLE, arena_east(275))
        .until_cast();
    s.advance(1.s());
    s.observe(axe).stunned.assert_true();
    (s, axe)
}

#[test]
#[ignore = "pv3 RED: a victim drawn into Black Hole is not told as moved by it: a second in live Dota 7029 has its motion under control (true), dotaoss tells no forced motion (None)"]
fn a_victim_drawn_into_black_hole_is_told_as_moved_by_it() {
    let (s, axe) = drawn_in();
    assert!(s.view(axe).forced.is_some(), "drawn in");
}

#[test]
#[ignore = "pv3 RED: the pull of Black Hole is told as put on for 2 ticks, so its icon is always about to run out: live Dota 7029 tells half a second, 15 ticks"]
fn the_pull_of_black_hole_is_told_for_the_half_second_it_is_put_on_for() {
    let (s, axe) = drawn_in();
    let pull = s.view(axe).effect(Ef::ENIGMA_BLACK_HOLE).unwrap();
    assert_eq!(pull.ticks_total.map(|t| t.count()), Some(15));
}

#[test]
#[ignore = "pv3 RED: Scepter Black Hole outer ring lays no modifier on outer-ring victims (live Dota 7029: modifier_enigma_black_hole_pull_scepter dur=0.50; dotaoss: none)"]
fn black_hole_scepter_outer_pull_lays_scepter_modifier() {
    // Axe at 700u from Black Hole center (outside 420u inner stun, inside 1000u Scepter pull).
    let (mut s, [enigma, axe]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(18)
            .learn(Ab::BLACK_HOLE, 3)
            .scepter(),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    let start = s.view(axe).pos;
    s.hero(enigma)
        .cast_on(Ab::BLACK_HOLE, arena_east(200))
        .until_cast();
    s.advance(1.s());
    // Control: Axe IS pulled inward by the Scepter outer ring and is NOT stunned.
    assert!(s.view(axe).pos.x < start.x, "outer ring pulls Axe inward");
    s.observe(axe).stunned.assert_false();
    let has_scepter_pull = s.view(axe).effects.iter().any(|row| {
        dotaoss_core::effect_def(row.id)
            .is_some_and(|def| def.key == "modifier_enigma_black_hole_pull_scepter")
    });
    assert!(
        has_scepter_pull,
        "live Dota 7029 lays modifier_enigma_black_hole_pull_scepter on outer-ring victims"
    );
}
