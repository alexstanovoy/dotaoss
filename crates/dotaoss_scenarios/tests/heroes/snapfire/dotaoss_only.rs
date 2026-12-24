//! What a client is told of Snapfire (Dota 7.42a, build 7029).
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
#[ignore = "pv3 RED: Lil' Shredder's buff is told without the shots that are left in it (live: count 5; dotaoss: none)"]
fn lil_shredder_counts_the_shots_it_has_left() {
    // Live, `modifier_snapfire_lil_shredder_buff` as it is cast: GetStackCount 5, GetDuration
    // 6.0. dotaoss tells the length and no count.
    let (mut s, [snapfire, _]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .level(7)
            .learn(Ab::LIL_SHREDDER, 4),
        Seat::dire(HeroId::LION).east(500).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(snapfire).cast(Ab::LIL_SHREDDER).until_cast();
    let told = told_rows(&s, snapfire, "modifier_snapfire_lil_shredder_buff");
    assert_eq!(told, [(Some(5), Some(6.s()))]);
}

#[test]
#[ignore = "pv3 RED: a hero in the hop of a Firesnap Cookie is told as standing on the ground (live: up to 257 units; dotaoss: no motion told)"]
fn firesnap_cookie_hop_is_told_as_a_flight() {
    // Live, the hop lasts 0.48 s and carries its hero up to 257 units above the ground.
    let (mut s, [snapfire, _]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .level(7)
            .learn(Ab::FIRESNAP_COOKIE, 4),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let start = s.view(snapfire).pos;
    s.hero(snapfire)
        .cast_on(Ab::FIRESNAP_COOKIE, snapfire)
        .until_cast();
    s.wait_until(1.s(), "the hop to begin", |s| s.view(snapfire).pos != start);
    s.advance(200.ms());
    // Control: she is on her way, 425 units forward in all.
    assert!(s.view(snapfire).dist_to(start) > 100.0);
    let height = s.view(snapfire).forced.map(|hop| hop.height.to_int());
    assert!(height > Some(100), "told at {height:?}");
}
