//! What a player sees of Brewmaster's effects. The expected clocks were read off `GetDuration`
//! and `GetRemainingTime` on Dota 7.42a build 7029.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

fn arena(skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::BREWMASTER).level(20).skills(skills),
        Seat::dire(HeroId::AXE).east(300).level(20),
    ])
    .passive()
    .build()
}

#[test]
#[ignore = "pv3 RED: Brewed Up strengthens the stance without an icon, where Dota shows it running down from 5 s (live act 5 s; dotaoss None)"]
fn brewed_up_shows_its_icon_and_clock() {
    // Dota 7029: `modifier_brewmaster_drunken_brawler_brewed_up` for 5 s after a cast, and
    // `modifier_brewmaster_drunken_brawler_brewed_up_hangover` for 9 s after it.
    let (mut s, [brew, _]) = arena(&[(Ab::THUNDER_CLAP, 4), (Ab::DRUNKEN_BRAWLER, 4)]);
    let sober = s.view(brew).armor;
    s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
    s.advance(100.ms());
    // Control: Earth's 9 armor became 22.5.
    assert_eq!(s.view(brew).armor - sober, Fixed::from_ratio(27, 2));
    assert_eq!(s.view(brew).effect_duration(Ef::BREWED_UP), Some(5.s()));
}

#[test]
#[ignore = "pv3 RED: a drench that is set alight keeps the clock it was laid with, where Dota's starts anew from what is left (live act 6.53 s of 6.53 s; dotaoss 6.57 s of 8 s)"]
fn cinder_brew_set_alight_starts_its_clock_anew() {
    // Dota 7029: laid for 5 s and set alight 1.47 s later, `GetDuration` turns to the 6.53 s then
    // left, so that the ring around the icon is full again. Here it turns to 8 with 6.5 left.
    let (mut s, [brew, foe]) = arena(&[(Ab::CINDER_BREW, 4), (Ab::THUNDER_CLAP, 4)]);
    s.hero(brew)
        .cast_on(Ab::CINDER_BREW, arena_east(300))
        .until_effect(foe, Ef::CINDER_BREW);
    s.advance(1.s());
    let clock = |s: &TestServer| {
        let foe = s.view_of(brew).seat_hero(foe).unwrap();
        (
            foe.effect_duration(Ef::CINDER_BREW).unwrap(),
            foe.effect_remaining(Ef::CINDER_BREW).unwrap(),
        )
    };
    let (_, before) = clock(&s);
    let cast = s.game_time();
    s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
    s.advance(100.ms());
    let (whole, left) = clock(&s);
    // Control: it lasts 3 s longer.
    let longer = left + (s.game_time() - cast) - before;
    assert_eq!((longer.as_secs_f64() * 30.0).round(), 90.0);
    assert!(
        whole - left <= 200.ms(),
        "0.1 s after it was set alight its clock tells {left:?} of {whole:?}"
    );
}

#[test]
#[ignore = "pv3 RED: a drench that is set alight shows a second icon, where Dota keeps to the one (live act 1 modifier; dotaoss 2 effects)"]
fn cinder_brew_set_alight_shows_one_icon() {
    // Dota 7029: `modifier_brewmaster_cinder_brew` slows and burns.
    let (mut s, [brew, foe]) = arena(&[(Ab::CINDER_BREW, 4), (Ab::THUNDER_CLAP, 4)]);
    s.hero(brew)
        .cast_on(Ab::CINDER_BREW, arena_east(300))
        .until_effect(foe, Ef::CINDER_BREW);
    s.advance(1.s());
    let mark = s.checkpoint();
    s.hero(brew).cast(Ab::THUNDER_CLAP).until_cast();
    s.advance(1100.ms());
    // Control: it burns.
    let burnt = s
        .events_for(brew)
        .since(mark)
        .damaged(foe)
        .by(Ab::CINDER_BREW)
        .amounts();
    assert_ne!(burnt.len(), 0);
    let shown: Vec<_> = s
        .view_of(brew)
        .seat_hero(foe)
        .unwrap()
        .effects
        .iter()
        .map(|e| e.id)
        .filter(|&id| [Ef::CINDER_BREW, Ef::CINDER_BREW_IGNITE].contains(&id))
        .collect();
    assert_eq!(shown, [Ef::CINDER_BREW]);
}
