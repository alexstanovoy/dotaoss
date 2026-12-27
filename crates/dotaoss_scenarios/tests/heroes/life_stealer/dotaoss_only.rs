//! What Lifestealer's client is told, read off live Dota 7.42a (build 7029) with
//! `GetAbilityByIndex` + `IsHidden` and `FindAllModifiers`.

use dotaoss_proto::{AbilityId as Ab, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

fn shown_bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    let bar = s.view(seat).as_view().abilities.iter();
    bar.filter(|a| a.visible()).map(|a| a.id).collect()
}

fn infested(host: Seat) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [ls, host]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(18)
            .learn(Ab::RAGE, 4)
            .learn(Ab::INFEST, 3)
            .scepter(),
        host.east(120),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    assert_eq!(
        shown_bar(&s, ls),
        [Ab::RAGE, Ab::OPEN_WOUNDS, Ab::FEAST, Ab::INFEST]
    );
    s.hero(ls).cast_on(Ab::INFEST, host).until_cast();
    s.advance(300.ms());
    (s, [ls, host])
}

#[test]
#[ignore = "pv3 RED: inside a host the bar holds on to every spell: live shows Consume alone, dotaoss Rage, Open Wounds, Feast, Infest and Consume"]
fn infest_leaves_consume_alone_on_the_bar() {
    let (mut s, [ls, _]) = infested(Seat::rad(HeroId::SVEN));
    let inside = shown_bar(&s, ls);
    s.hero(ls).cast(Ab::CONSUME);
    s.advance(500.ms());
    // Control: outside, the four are back.
    assert_eq!(
        shown_bar(&s, ls),
        [Ab::RAGE, Ab::OPEN_WOUNDS, Ab::FEAST, Ab::INFEST]
    );
    assert_eq!(inside, [Ab::CONSUME]);
}

/// Live holds a second effect on an enemy host, "You are infested by an enemy hero", for the
/// four seconds the Scepter gives.
#[test]
#[ignore = "pv3 RED: an infested enemy is told no time: live counts 4 s down on it, dotaoss shows an effect without a clock"]
fn an_infested_enemy_is_told_how_long_it_lasts() {
    let (s, [_, host]) = infested(Seat::dire(HeroId::PUDGE));
    let told: Vec<_> = s
        .view(host)
        .as_view()
        .effects
        .iter()
        .filter(|e| e.inflictor == Some(Inflictor::Ability(Ab::INFEST)))
        .collect();
    assert!(!told.is_empty(), "the host is told of Infest");
    let clocks: Vec<_> = told.iter().filter_map(|e| e.ticks_total).collect();
    assert_eq!(clocks.iter().map(|t| t.count()).collect::<Vec<_>>(), [120]);
}

/// Live Dota 7.42a (`GetEffectiveCastRange`): Open Wounds cast range scales 300/400/500/600 by rank.
#[test]
#[ignore = "pv3 RED: Open Wounds told reach stays at rank 1 (live: 300/400/500/600; dotaoss: 300 at every rank)"]
fn open_wounds_told_reach_grows_with_its_rank() {
    let (mut s, [ls]) = TestServer::arena([Seat::rad(HeroId::LIFE_STEALER).level(18)])
        .passive()
        .build();
    let told = [(); 4].map(|()| {
        s.hero(ls).learn(Ab::OPEN_WOUNDS, 1);
        s.advance(100.ms());
        s.view(ls).ability(Ab::OPEN_WOUNDS).range()
    });
    assert_eq!(told[0], Some(300), "rank 1 is told right");
    assert_eq!(told, [300, 400, 500, 600].map(Some));
}
