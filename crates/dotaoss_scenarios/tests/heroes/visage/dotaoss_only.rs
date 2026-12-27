//! What the client is told about Visage: the layers of his cloak and the reach of his casts.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Gravekeeper's Cloak tells no count of its layers: live 4, dotaoss none"]
fn gravekeepers_cloak_counts_its_layers() {
    let (mut s, [visage]) = TestServer::arena([Seat::rad(HeroId::VISAGE)
        .level(12)
        .learn(Ab::GRAVEKEEPERS_CLOAK, 4)])
    .build();
    s.advance(300.ms());
    let cloak = s.view(visage).effect(Ef::GRAVEKEEPERS_CLOAK);
    assert_eq!(
        cloak.expect("worn from the start").time.map(|t| t.total),
        None
    );
    let layers = s.view(visage).effect_stacks(Ef::GRAVEKEEPERS_CLOAK);
    assert_eq!(layers, Some(4));
}

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 825 with an Aether Lens, dotaoss 625"]
fn grave_chill_reach_includes_an_aether_lens() {
    let (mut s, [visage]) = TestServer::arena([Seat::rad(HeroId::VISAGE)
        .level(12)
        .learn(Ab::GRAVE_CHILL, 1)])
    .build();
    let reach = |s: &TestServer| s.view(visage).ability(Ab::GRAVE_CHILL).range();
    assert_eq!(reach(&s), Some(625));
    s.hero(visage).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(825));
}

#[test]
#[ignore = "pv3 RED: Soul Assumption charges have no modifier row in Visage's client view (live 7029 shows modifier_visage_soul_assumption stacks=3 duration=None, dotaoss None)"]
fn soul_assumption_charges_appear_as_a_counted_modifier_on_visage() {
    // Live Dota 7029: learning Soul Assumption places `modifier_visage_soul_assumption` on Visage
    // with duration -1 (None) and GetStackCount 0, rising to 3 after 300 nearby hero damage.
    use dotaoss_core::effect_def;
    use dotaoss_proto::DamageKind;
    let (mut s, [visage, foe]) = TestServer::arena([
        Seat::rad(HeroId::VISAGE)
            .level(10)
            .learn(Ab::SOUL_ASSUMPTION, 4),
        Seat::dire(HeroId::PUDGE).east(300).item("item_heart"),
    ])
    .passive()
    .with_spectator()
    .build();
    s.advance(100.ms());
    let sa_row = |s: &TestServer| {
        s.view(visage).effects.iter().find_map(|row| {
            let def = effect_def(row.id)?;
            (def.key == "modifier_visage_soul_assumption")
                .then_some((row.stacks, row.time.map(|t| t.total)))
        })
    };
    s.hero(visage).hit(foe, 300, DamageKind::Pure);
    s.advance(100.ms());
    assert_eq!(sa_row(&s), Some((Some(3), None)));
}
