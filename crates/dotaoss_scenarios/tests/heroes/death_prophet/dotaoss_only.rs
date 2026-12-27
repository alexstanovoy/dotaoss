//! What a client is told of Death Prophet (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetName`,
//! `GetStackCount` and `GetDuration` of its modifiers.

use dotaoss_scenarios::Build as _;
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
#[ignore = "pv3 RED: Death Prophet is told nothing of the Spirit Siphon she drinks from (live: one row of 6 s; dotaoss: no row)"]
fn spirit_siphon_is_told_on_death_prophet_for_its_six_seconds() {
    // Live, she wears `modifier_death_prophet_spirit_siphon`, GetDuration 6.0, beside the
    // `..._slow` of her victim. dotaoss tells the victim's alone.
    let (mut s, [prophet, lion]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET)
            .level(7)
            .learn(Ab::SPIRIT_SIPHON, 4),
        Seat::dire(HeroId::LION).east(300).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(prophet)
        .cast_on(Ab::SPIRIT_SIPHON, lion)
        .until_cast();
    s.advance(100.ms());
    // Control: the victim's row has the length of live.
    let slow = "modifier_death_prophet_spirit_siphon_slow";
    assert_eq!(told_rows(&s, lion, slow), [(None, Some(6.s()))]);
    let siphon = "modifier_death_prophet_spirit_siphon";
    assert_eq!(told_rows(&s, prophet, siphon), [(None, Some(6.s()))]);
}
