//! What a player sees of Static Link. The expected clock and counts were read off `GetDuration`
//! and `GetStackCount` on Dota 7.42a build 7029.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

/// A rank 4 link that has drained the 24 damage of a second.
fn linked() -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [razor, foe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR).level(20).learn(Ab::STATIC_LINK, 4),
        Seat::dire(HeroId::AXE).east(300).level(20),
    ])
    .passive()
    .build();
    let bare = s.view(razor).attack_damage_min;
    s.hero(razor)
        .cast_on(Ab::STATIC_LINK, foe)
        .until_effect(razor, Ef::STATIC_LINK_BUFF);
    s.advance(1.s());
    // Control: Razor hits harder by them.
    assert_eq!(s.view(razor).attack_damage_min - bare, 24);
    (s, [razor, foe])
}

#[test]
#[ignore = "pv3 RED: the icons of Static Link have no count, where Dota's show the damage drained (live act 24 and 24; dotaoss None and None)"]
fn static_link_icons_count_the_damage_drained() {
    // Dota 7029: 24 after a second at 24 a second, on Razor and on its target alike.
    let (s, [razor, foe]) = linked();
    let (thief, victim) = (s.view(razor), s.view_of(razor).seat_hero(foe).unwrap());
    assert_eq!(
        [
            thief.effect_stacks(Ef::STATIC_LINK_BUFF),
            victim.effect_stacks(Ef::STATIC_LINK_DEBUFF),
        ],
        [Some(24), Some(24)]
    );
}

#[test]
#[ignore = "pv3 RED: the icons of Static Link have no clock while it drains, where Dota's run down from 18 s (live act 18 s and 18 s; dotaoss None and None)"]
fn static_link_icons_run_down_while_it_drains() {
    // Dota 7029 lays both for the whole `drain_duration` (18 s at rank 4) as the link begins.
    let (s, [razor, foe]) = linked();
    let (thief, victim) = (s.view(razor), s.view_of(razor).seat_hero(foe).unwrap());
    assert_eq!(
        [
            thief.effect_duration(Ef::STATIC_LINK_BUFF),
            victim.effect_duration(Ef::STATIC_LINK_DEBUFF),
        ],
        [Some(18.s()), Some(18.s())]
    );
}
