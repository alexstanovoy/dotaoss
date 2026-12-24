//! What a client is told of Bloodseeker's Thirst (Dota 7.42a, build 7029).
//!
//! The rows of his buff bar are read through `.view()`, which the VScript export has no word for.
//! The expected ones are those a dedicated build 7029 server holds in the same scenario.

use dotaoss_proto::{AbilityId as Ab, HeroId, Inflictor};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

use dotaoss_scenarios::helpers::fx;

/// Bloodseeker with Thirst and an Axe of `health` out of 700.
fn thirsting(health: i32) -> (TestServer, SeatHandle) {
    let (mut s, [bloodseeker, axe]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER).level(7).learn(Ab::THIRST, 4),
        Seat::dire(HeroId::AXE).east(1000),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(axe).set_vitals(Some(health), None);
    s.advance(200.ms());
    // Control: Thirst is at work, for its whole 36 %.
    s.observe(bloodseeker)
        .move_speed
        .assert_ratio(290 * 136, 100, "Thirst at rank 4");
    (s, bloodseeker)
}

#[test]
#[ignore = "pv3 RED: Thirst's buff is told without the health percentage it counts (live: count 75; dotaoss: none)"]
fn thirst_counts_the_health_it_feeds_on() {
    // Live, on Bloodseeker beside an enemy at 20 % health: `modifier_bloodseeker_thirst` with
    // GetStackCount 75, the most one enemy adds. dotaoss tells no count.
    let (s, bloodseeker) = thirsting(140);
    let thirst = s
        .view(bloodseeker)
        .effect_from(Inflictor::Ability(Ab::THIRST))
        .expect("Thirst is told while an enemy bleeds");
    assert_eq!(thirst.stacks, Some(75));
}

#[test]
#[ignore = "pv3 RED: Thirst's buff is told with a clock of two ticks that never runs down (live: no clock; dotaoss: 2 of 2 ticks)"]
fn thirst_is_told_without_a_clock() {
    // Live, `modifier_bloodseeker_thirst` and `modifier_bloodseeker_thirst_speed` have a
    // GetDuration of -1. dotaoss tells 2 ticks left out of 2 for as long as Thirst lasts.
    let (s, bloodseeker) = thirsting(140);
    let thirst = s
        .view(bloodseeker)
        .effect_from(Inflictor::Ability(Ab::THIRST))
        .expect("Thirst is told while an enemy bleeds");
    assert_eq!((thirst.ticks_left, thirst.ticks_total), (None, None));
}

#[test]
fn thirst_row_leaves_the_buff_bar_with_its_speed() {
    let (mut s, [bloodseeker, axe]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER).level(7).learn(Ab::THIRST, 4),
        Seat::dire(HeroId::AXE).east(1000),
    ])
    .passive()
    .with_spectator()
    .build();
    let thirst = Inflictor::Ability(Ab::THIRST);
    s.advance(200.ms());
    assert!(!s.view(bloodseeker).has_effect_from(thirst));

    s.hero(axe).set_vitals(Some(140), None);
    s.advance(200.ms());
    assert!(s.view(bloodseeker).has_effect_from(thirst));

    s.hero(axe).set_pools(100, 100);
    s.advance(200.ms());
    assert!(!s.view(bloodseeker).has_effect_from(thirst));
    s.observe(bloodseeker).move_speed.assert_eq(fx(290));
}

#[test]
#[ignore = "pv3 RED: the told reach of an ability leaves out the cast range its owner's talent adds (live: 1200; dotaoss: 800)"]
fn rupture_told_reach_includes_its_talent() {
    // Live, `bloodseeker_rupture`: 800, and 1200 with `special_bonus_unique_bloodseeker_3`.
    // dotaoss casts it that far and tells 800 for both.
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(20)
            .learn(Ab::RUPTURE, 3),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .with_spectator()
    .build();
    assert_eq!(s.view(hero).ability(Ab::RUPTURE).range, Some(800));
    s.hero(hero).talent("special_bonus_unique_bloodseeker_3");
    s.advance(100.ms());
    assert_eq!(s.view(hero).ability(Ab::RUPTURE).range, Some(1200));
}
