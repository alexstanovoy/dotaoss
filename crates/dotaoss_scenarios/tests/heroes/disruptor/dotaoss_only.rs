//! What the client is told of Disruptor beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the reach told of Glimpse is that of its first rank: live Dota 7029 tells 600, 1000, 1400, 1800, dotaoss 600 at every rank"]
fn the_reach_told_of_glimpse_grows_with_its_rank() {
    let (mut s, [disruptor, axe]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR).level(12),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .passive()
    .facing_each_other()
    .build();
    let mut told = Vec::new();
    for _ in 1..=4 {
        s.hero(disruptor).learn(Ab::GLIMPSE, 1);
        s.advance(100.ms());
        s.observe(axe).alive.assert_true();
        told.push(s.view(disruptor).ability(Ab::GLIMPSE).range);
    }
    assert_eq!(told, [Some(600), Some(1000), Some(1400), Some(1800)]);
}

#[test]
#[ignore = "pv3 RED: the reach told of a spell leaves out the cast range of its caster: with an Aether Lens live Dota 7029 tells 1000 for Thunder Strike, dotaoss 800"]
fn the_reach_told_of_thunder_strike_grows_with_an_aether_lens() {
    let (mut s, [disruptor, axe]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(12)
            .learn(Ab::THUNDER_STRIKE, 4),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.observe(axe).alive.assert_true();
    // Control: its own reach.
    assert_eq!(
        s.view(disruptor).ability(Ab::THUNDER_STRIKE).range,
        Some(800)
    );
    s.hero(disruptor).item("item_aether_lens");
    s.advance(100.ms());
    s.observe(axe).alive.assert_true();
    assert_eq!(
        s.view(disruptor).ability(Ab::THUNDER_STRIKE).range,
        Some(1000)
    );
}
