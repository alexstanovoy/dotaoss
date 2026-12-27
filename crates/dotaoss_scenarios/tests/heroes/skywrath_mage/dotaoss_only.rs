//! What a client is told of Skywrath Mage (Dota 7.42a, build 7029).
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

fn bolted(bolts: usize) -> (TestServer, SeatHandle) {
    let (mut s, [mage, lion]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(18)
            .learn(Ab::ARCANE_BOLT, 4)
            .shard(),
        Seat::dire(HeroId::LION).east(500).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    for _ in 0..bolts {
        s.hero(mage).refresh_hero(true, true);
        s.hero(mage).cast_on(Ab::ARCANE_BOLT, lion).until_cast();
        s.advance(1200.ms());
    }
    (s, mage)
}

#[test]
#[ignore = "pv3 RED: each spell adds a row of the scion's shield instead of a count to the one (live: one row counting 3; dotaoss: 3 rows counting 40)"]
fn scion_shield_is_told_as_one_row_that_counts_its_spells() {
    // Live, `modifier_skywrath_mage_shield_barrier` after three spells: one row, GetStackCount
    // 3, GetDuration 10.0. dotaoss tells three rows, each with the points of its shield as its
    // count.
    let shield = "modifier_skywrath_mage_shield_barrier";
    let (s, mage) = bolted(3);
    // Control: the shield is on, for the 10 s of live.
    assert_eq!(told_rows(&s, mage, shield)[0].1, Some(10.s()));
    assert_eq!(told_rows(&s, mage, shield), [(Some(3), Some(10.s()))]);
}

#[test]
#[ignore = "pv3 RED: each spell adds a row of the Shard's bonus instead of a count to the one (live: one row counting 3; dotaoss: 3 rows counting 1)"]
fn shard_bonus_is_told_as_one_row_that_counts_its_spells() {
    // Live, `modifier_skywrath_mage_shard_bonus_counter` after three spells: one row,
    // GetStackCount 3, GetDuration 25.0. dotaoss tells three rows of one.
    let bonus = "modifier_skywrath_mage_shard_bonus_counter";
    let (s, mage) = bolted(1);
    // Control: after one spell both tell one of one.
    assert_eq!(told_rows(&s, mage, bonus), [(Some(1), Some(25.s()))]);
    let (s, mage) = bolted(3);
    assert_eq!(told_rows(&s, mage, bonus), [(Some(3), Some(25.s()))]);
}

#[test]
#[ignore = "pv3 RED: the told reach of an ability is its first rank's at every rank (live: 700/750/800/850; dotaoss: 700 at each)"]
fn ancient_seal_told_reach_grows_with_its_rank() {
    // Live, `skywrath_mage_ancient_seal`: 700 / 750 / 800 / 850. dotaoss casts it that far and tells 700 at every rank.
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE).level(18),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let told = [(); 4].map(|()| {
        s.hero(hero).learn(Ab::ANCIENT_SEAL, 1);
        s.advance(100.ms());
        s.view(hero).ability(Ab::ANCIENT_SEAL).range()
    });
    assert_eq!(told, [700, 750, 800, 850].map(Some));
}

#[test]
#[ignore = "pv3 RED: told cast range omits Aether Lens (+200) and L10L (+125) talent: live Arcane Bolt 1200 / Mystic Flare 1400, Rust Some(875)"]
fn arcane_bolt_told_reach_includes_aether_lens_and_l10l_talent() {
    // Live Dota 7029 (`GetEffectiveCastRange`): Arcane Bolt bare 875, with Aether Lens (+200)
    // 1075, and with L10L (+125) + Aether Lens 1200; Mystic Flare bare 1200, with Aether Lens 1400.
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(10)
            .learn(Ab::ARCANE_BOLT, 1)
            .learn(Ab::MYSTIC_FLARE, 1),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    // Control: bare ranges match live (875 and 1200).
    assert_eq!(s.view(hero).ability(Ab::ARCANE_BOLT).range(), Some(875));
    assert_eq!(s.view(hero).ability(Ab::MYSTIC_FLARE).range(), Some(1200));

    s.hero(hero)
        .item("item_aether_lens")
        .talent("special_bonus_unique_skywrath_6");
    s.advance(100.ms());
    assert_eq!(s.view(hero).ability(Ab::ARCANE_BOLT).range(), Some(1200));
    assert_eq!(s.view(hero).ability(Ab::MYSTIC_FLARE).range(), Some(1400));
}
