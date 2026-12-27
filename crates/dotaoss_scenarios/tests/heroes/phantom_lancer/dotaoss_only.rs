//! What the client is told of Phantom Lancer beside live Dota 7.42a build 7029: view fields are
//! not `observe()` properties, so each expected value was read off live by script and is quoted.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: Doppelganger vanish modifier key differs from live Dota 7029 (live: modifier_phantomlancer_dopplewalk_phase; dotaoss: modifier_phantom_lancer_doppelwalk_phase)"]
fn doppelganger_vanish_has_the_name_of_dota() {
    let (mut s, [pl, _axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(7)
            .learn(Ab::DOPPELGANGER, 4),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(pl)
        .cast_on(Ab::DOPPELGANGER, arena_east(200))
        .until_cast();
    s.advance(300.ms());
    // Control: PL is banished and invulnerable mid-Doppelganger.
    s.observe(pl).invulnerable.assert_true();
    let keys: Vec<&'static str> = s
        .view(pl)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("doppel") || key.contains("doppl"))
        .collect();
    assert_eq!(keys, vec!["modifier_phantomlancer_dopplewalk_phase"]);
}
