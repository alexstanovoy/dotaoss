//! What the client is told about Lich: the reach of Sinister Gaze with an Aether Lens and the
//! visibility of Ice Spire before Aghanim's Shard. Every value below was read off live Dota 7.42a
//! (build 7029) via `GetEffectiveCastRange` and `GetAbilityByIndex` + `IsHidden`.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Sinister Gaze told reach omits Aether Lens cast range bonus (live 7029: 800; dotaoss: 600)"]
fn sinister_gaze_reach_includes_an_aether_lens() {
    let (mut s, [lich]) =
        TestServer::arena([Seat::rad(HeroId::LICH).level(7).learn(Ab::SINISTER_GAZE, 4)]).build();
    let reach = |s: &TestServer| s.view(lich).ability(Ab::SINISTER_GAZE).range();
    assert_eq!(reach(&s), Some(600));
    s.hero(lich).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(800));
}

#[test]
fn ice_spire_is_hidden_before_shard() {
    let (mut s, [lich, _]) =
        TestServer::arena([Seat::rad(HeroId::LICH), Seat::dire(HeroId::SVEN).east(900)])
            .passive()
            .build();
    s.advance(200.ms());
    let bar = |s: &TestServer| -> Vec<Ab> {
        s.view(lich)
            .as_view()
            .abilities
            .iter()
            .filter(|a| a.visible())
            .map(|a| a.id)
            .collect()
    };
    assert_eq!(
        bar(&s),
        [
            Ab::FROST_BLAST,
            Ab::FROST_SHIELD,
            Ab::SINISTER_GAZE,
            Ab::DEATH_CHARGE,
            Ab::CHAIN_FROST,
        ]
    );
    s.hero(lich).shard();
    s.advance(200.ms());
    assert!(s.view(lich).ability(Ab::ICE_SPIRE).visible());
}
