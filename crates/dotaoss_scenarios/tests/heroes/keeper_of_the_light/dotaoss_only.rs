//! What Keeper of the Light's client is told, read off live Dota 7.42a (build 7029) with
//! `GetStackCount`.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, ForcedPhase, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

/// The count grows with the way its victim walks: 24 after a second of it on live.
#[test]
#[ignore = "pv3 RED: Solar Bind tells no count of how strong it has grown: live reads 24 once its victim has walked for a second, dotaoss none"]
fn solar_bind_counts_how_strong_it_has_grown() {
    let (mut s, [kotl, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(18)
            .learn(Ab::SPIRIT_FORM, 3),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .passive()
    .build();
    s.hero(kotl).cast(Ab::SPIRIT_FORM);
    s.advance(400.ms());
    s.hero(kotl).cast_on(Ab::SOLAR_BIND, foe).until_cast();
    s.hero(foe).move_to(arena_east(900));
    s.advance(1.s());
    // Control: it is on the one who walks.
    assert!(s.view(foe).has_effect(Ef::SOLAR_BIND));
    let grown = s.view(foe).effect_stacks(Ef::SOLAR_BIND);
    assert!(
        grown.is_some_and(|n| (20..=28).contains(&n)),
        "told {grown:?}"
    );
}

/// Live's `modifier_blinding_light_knockback` is a motion of 0.6 s.
#[test]
#[ignore = "pv3 RED: the view tells nothing of Blinding Light's push: live moves Pudge 400 units in 0.6 s as a forced motion, dotaoss moves him the same and tells none"]
fn blinding_light_push_is_told_as_forced() {
    let (mut s, [kotl, pudge]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(10)
            .learn(Ab::BLINDING_LIGHT, 4),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, arena_east(300))
        .until_cast();
    s.advance(300.ms());
    // Control: he is on his way.
    assert!(s.view(pudge).pos.x > arena_east(500).x);
    let forced = s.view(pudge).as_view().forced;
    assert_eq!(
        forced.map(|f| (f.inflictor, f.phase)),
        Some((
            Some(dotaoss_proto::Inflictor::Ability(Ab::BLINDING_LIGHT)),
            ForcedPhase::Pushed
        ))
    );
}

#[test]
#[ignore = "pv3 RED: Will-O-Wisp beacon effect uses an invented key (live 7029 modifier_keeper_of_the_light_will_o_wisp_aura, dotaoss modifier_keeper_of_the_light_will_o_wisp_beacon)"]
fn will_o_wisp_beacon_effect_has_the_name_of_dota() {
    let (mut s, [kotl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT)
            .level(18)
            .learn(Ab::SPIRIT_FORM, 3)
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .passive()
    .build();
    s.hero(kotl)
        .cast_on(Ab::WILL_O_WISP, arena_east(250))
        .until_cast();
    let beacon = s.summoned(kotl, Ab::WILL_O_WISP, super::WISP_KEY, 0);
    s.advance(200.ms());
    // Control: the Ignis Fatuus beacon is alive and carries a non-lifetime Will-O-Wisp effect.
    let key = s
        .unit_view(beacon)
        .effects
        .iter()
        .filter(|e| e.inflictor == Some(dotaoss_proto::Inflictor::Ability(Ab::WILL_O_WISP)))
        .filter_map(|e| e.id.key())
        .find(|&k| k != "modifier_kill");
    assert_eq!(key, Some("modifier_keeper_of_the_light_will_o_wisp_aura"));
}
