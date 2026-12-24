//! What a client is told of Shadow Demon (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetName`,
//! `GetStackCount` and `GetDuration` of its modifiers.

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, effect};

/// The rows one effect takes in the buff bar: the count and the full length each shows.
fn told_rows(
    s: &TestServer,
    bearer: SeatHandle,
    key: &str,
) -> Vec<(Option<u32>, Option<Duration>)> {
    let view = s.view(bearer);
    let id = effect(key);
    let length = view.effect_duration(id);
    let rows = view.effects.iter().filter(|row| row.id == id);
    rows.map(|row| (row.stacks, length)).collect()
}

#[test]
#[ignore = "pv3 RED: Demonic Purge is told without its five seconds (live: 5 s; dotaoss: no clock)"]
fn demonic_purge_is_told_with_its_length() {
    // Live, `modifier_shadow_demon_purge_slow`: GetDuration 5.0. dotaoss tells a row without a
    // clock, as of an effect that never ends.
    let (mut s, [demon, lion]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(18)
            .learn(Ab::DEMONIC_PURGE, 3),
        Seat::dire(HeroId::LION).east(500).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    let purge = "modifier_shadow_demon_purge_slow";
    s.hero(demon).cast_on(Ab::DEMONIC_PURGE, lion).until_cast();
    assert_eq!(told_rows(&s, lion, purge), [(None, Some(5.s()))]);
    // Control: it does end, after those five seconds.
    s.advance(5200.ms());
    assert_eq!(told_rows(&s, lion, purge), []);
}

#[test]
#[ignore = "pv3 RED: the told reach of an ability is its first rank's at every rank (live: 700/775/850/925; dotaoss: 700 at each)"]
fn disseminate_told_reach_grows_with_its_rank() {
    // Live, `shadow_demon_disseminate`: 700 / 775 / 850 / 925. dotaoss casts it that far and tells 700 at every rank.
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON).level(18),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let told = [(); 4].map(|()| {
        s.hero(hero).learn(Ab::DISSEMINATE, 1);
        s.advance(100.ms());
        s.view(hero).ability(Ab::DISSEMINATE).range
    });
    assert_eq!(told, [700, 775, 850, 925].map(Some));
}
