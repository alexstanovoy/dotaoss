//! What the client is told about Io / Wisp beside live Dota 7.42a (`build 7029`).

use dotaoss_core::effect_def;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Tether told cast range ignores Aether Lens (live Dota 7029: 1800 with Aether Lens; dotaoss: 1600)"]
fn tether_told_reach_includes_an_aether_lens() {
    // Live Dota 7029: Tether GetEffectiveCastRange is 1600 bare and 1800 with Aether Lens.
    let (mut s, [io]) =
        TestServer::arena([Seat::rad(HeroId::WISP).level(7).learn(Ab::WISP_TETHER, 4)]).build();
    let reach = |s: &TestServer| s.view(io).ability(Ab::WISP_TETHER).range();
    // Control: bare reach is 1600.
    assert_eq!(reach(&s), Some(1600));
    s.hero(io).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(1800));
}

#[test]
#[ignore = "pv3 RED: Tether emits no cooldown modifier while linked (live Dota 7029: modifier_wisp_tether_cooldown dur=12s; dotaoss: only modifier_wisp_tether)"]
fn tether_shows_its_cooldown_modifier_while_linked() {
    // Live Dota 7029 puts `modifier_wisp_tether_cooldown` (dur = 12 s) on Io while Tethered.
    let (mut s, [io, ally]) = TestServer::arena([
        Seat::rad(HeroId::WISP).level(7).learn(Ab::WISP_TETHER, 4),
        Seat::rad(HeroId::SVEN).east(220),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(io).cast_on(Ab::WISP_TETHER, ally);
    s.advance(150.ms());
    // Control: Io wears modifier_wisp_tether.
    assert!(s.view(io).effect(Ef::WISP_TETHER).is_some());
    let keys: Vec<&str> = s
        .view(io)
        .effects
        .iter()
        .filter_map(|row| effect_def(row.id).map(|def| def.key))
        .collect();
    assert!(
        keys.contains(&"modifier_wisp_tether_cooldown"),
        "expected live modifier_wisp_tether_cooldown while tethered, got {keys:?}"
    );
}
