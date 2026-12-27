//! What the client is told of Disruptor beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_core::effect_def;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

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
        told.push(s.view(disruptor).ability(Ab::GLIMPSE).range());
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
        s.view(disruptor).ability(Ab::THUNDER_STRIKE).range(),
        Some(800)
    );
    s.hero(disruptor).item("item_aether_lens");
    s.advance(100.ms());
    s.observe(axe).alive.assert_true();
    assert_eq!(
        s.view(disruptor).ability(Ab::THUNDER_STRIKE).range(),
        Some(1000)
    );
}

/// Live Dota 7029 lays `modifier_disruptor_thunderstrike_slow` (no underscore between `thunder`
/// and `strike`) on each Thunder Strike hit.
#[test]
#[ignore = "pv3 RED: Thunder Strike's slow modifier uses a misspelled key: live modifier_disruptor_thunderstrike_slow, dotaoss modifier_disruptor_thunder_strike_slow"]
fn thunder_strike_slow_has_the_name_of_dota() {
    let (mut s, [disruptor, sven]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(12)
            .learn(Ab::THUNDER_STRIKE, 4),
        Seat::dire(HeroId::SVEN).east(350),
    ])
    .passive()
    .build();
    s.hero(disruptor)
        .cast_on(Ab::THUNDER_STRIKE, sven)
        .until_cast();
    s.advance(100.ms());
    // Control: Thunder Strike itself is on Sven.
    assert!(s.view(sven).has_effect(Ef::THUNDER_STRIKE));
    let keys: Vec<&str> = s
        .view(sven)
        .as_view()
        .effects
        .iter()
        .filter(|e| e.inflictor == Some(Inflictor::Ability(Ab::THUNDER_STRIKE)))
        .filter_map(|e| effect_def(e.id).map(|d| d.key))
        .collect();
    assert!(
        keys.contains(&"modifier_disruptor_thunderstrike_slow"),
        "expected modifier_disruptor_thunderstrike_slow, got {keys:?}"
    );
}

/// Live Dota 7029 keeps `disruptor_kinetic_fence` hidden (`IsHidden() == true`) until Disruptor
/// owns an Aghanim's Shard.
#[test]
fn kinetic_fence_stays_hidden_before_shard() {
    let (mut s, [disruptor, _]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR).level(12),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let fence_visible = |s: &TestServer| {
        s.view(disruptor)
            .as_view()
            .abilities
            .iter()
            .find(|a| a.id == Ab::KINETIC_FENCE)
            .is_some_and(|a| a.visible())
    };
    // Control: Thunder Strike is visible on the bar.
    assert!(
        s.view(disruptor)
            .as_view()
            .abilities
            .iter()
            .any(|a| a.id == Ab::THUNDER_STRIKE && a.visible())
    );
    assert!(!fence_visible(&s));
    s.hero(disruptor).shard();
    s.advance(100.ms());
    assert!(fence_visible(&s));
}

/// Live Dota 7029 adds `modifier_disruptor_static_storm_mute` alongside
/// `modifier_disruptor_static_storm` when Scepter Static Storm mutes an enemy.
#[test]
#[ignore = "pv3 RED: Scepter Static Storm lays no mute modifier in the view: live has modifier_disruptor_static_storm_mute, dotaoss only modifier_disruptor_static_storm"]
fn scepter_static_storm_shows_its_mute_effect_of_dota() {
    let (mut s, [disruptor, sven]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(18)
            .learn(Ab::STATIC_STORM, 3)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::SVEN).east(300),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(disruptor)
        .cast_on(Ab::STATIC_STORM, arena_east(300))
        .until_cast();
    s.advance(400.ms());
    // Control: Sven is both silenced and muted in Static Storm.
    assert!(s.view(sven).has_effect(Ef::STATIC_STORM));
    assert!(s.view(sven).is_muted());
    let keys: Vec<&str> = s
        .view(sven)
        .as_view()
        .effects
        .iter()
        .filter_map(|e| effect_def(e.id).map(|d| d.key))
        .collect();
    assert!(
        keys.contains(&"modifier_disruptor_static_storm_mute"),
        "expected modifier_disruptor_static_storm_mute, got {keys:?}"
    );
}
