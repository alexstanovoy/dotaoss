//! What the client is told about Earth Spirit beside live Dota 7.42a (`build 7029`).

use dotaoss_core::effect_def;
use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, effect};

#[test]
fn geomagnetic_grip_told_reach_grows_with_rank_and_aether_lens() {
    // Live Dota 7029: Geomagnetic Grip GetEffectiveCastRange is 1000/1100/1200/1300 by rank,
    // and 1500 at R4 with Aether Lens.
    let (mut s, [es]) = TestServer::arena([Seat::rad(HeroId::EARTH_SPIRIT).level(20)]).build();
    let mut told = Vec::new();
    for _ in 0..4 {
        s.hero(es).learn(Ab::GEOMAGNETIC_GRIP, 1);
        s.advance(100.ms());
        told.push(s.view(es).ability(Ab::GEOMAGNETIC_GRIP).range());
    }
    // Control: rank 1 matches 1000.
    assert_eq!(told[0], Some(1000));
    assert_eq!(told, [1000, 1100, 1200, 1300].map(Some));
    s.hero(es).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(es).ability(Ab::GEOMAGNETIC_GRIP).range(), Some(1500));
}

#[test]
fn enchant_remnant_petrify_has_the_name_of_dota() {
    // Live Dota 7029 puts `modifier_earthspirit_petrify` on a petrified enemy hero;
    // dotaoss uses `modifier_earth_spirit_petrify_enemy`.
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).level(18).scepter(),
        Seat::dire(HeroId::SVEN).east(120).level(10),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(es).cast_on(Ab::PETRIFY, foe).until_cast();
    s.advance(100.ms());
    let keys: Vec<&str> = s
        .view(foe)
        .effects
        .iter()
        .filter_map(|row| effect_def(row.id).map(|def| def.key))
        .collect();
    // Control: enemy carries a petrify modifier.
    assert!(
        keys.iter().any(|k| k.contains("petrify")),
        "control: petrified enemy has a petrify effect: {keys:?}"
    );
    assert!(
        keys.contains(&"modifier_earthspirit_petrify"),
        "expected live key modifier_earthspirit_petrify, got {keys:?}"
    );
}

#[test]
fn stone_remnant_used_buff_has_the_name_of_dota() {
    // Live Dota 7029 updates `modifier_earth_spirit_stone_caller_innate` (dur = 10 s) when Earth
    // Spirit interacts with a Stone Remnant; dotaoss lays `modifier_earth_spirit_stone_caller_buff`.
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(10)
            .learn(Ab::BOULDER_SMASH, 4),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(80));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::BOULDER_SMASH, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    let keys: Vec<&str> = s
        .view(es)
        .effects
        .iter()
        .filter_map(|row| effect_def(row.id).map(|def| def.key))
        .collect();
    // Control: Earth Spirit wears a stone_caller modifier after kicking a stone.
    assert!(
        keys.iter().any(|k| k.contains("stone_caller")),
        "control: Earth Spirit has a stone_caller modifier: {keys:?}"
    );
    assert!(
        keys.contains(&"modifier_earth_spirit_stone_caller_innate"),
        "expected live key modifier_earth_spirit_stone_caller_innate, got {keys:?}"
    );
}

#[test]
#[ignore = "pv3 RED: an enchanted ally wears a modifier Dota does not have"]
fn enchanted_ally_wears_the_petrify_of_dota() {
    let (mut s, [spirit, ally]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).level(18).scepter(),
        Seat::rad(HeroId::LION).east(150).level(10),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(spirit).cast_on(Ab::PETRIFY, ally).until_cast();
    s.advance(200.ms());
    s.observe(ally).stunned.assert_true();
    s.observe(ally)
        .has_effect(effect("modifier_earthspirit_petrify"))
        .assert_true();
}
