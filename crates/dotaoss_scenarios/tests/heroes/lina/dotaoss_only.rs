//! What the client is told about Lina: the reach of her casts and her effect rows.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 1275 with an Aether Lens, dotaoss 1075"]
fn dragon_slave_reach_includes_an_aether_lens() {
    let (mut s, [lina]) =
        TestServer::arena([Seat::rad(HeroId::LINA).level(10).learn(Ab::DRAGON_SLAVE, 1)]).build();
    assert_eq!(s.view(lina).ability(Ab::DRAGON_SLAVE).range(), Some(1075));
    s.hero(lina).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(lina).ability(Ab::DRAGON_SLAVE).range(), Some(1275));
}

/// Live Dota 7029: rank 4 Fiery Soul gives +28 attack speed and +2.5% move speed per stack,
/// which `effect_stat` should report for its tooltip row.
#[test]
#[ignore = "pv3 RED: LINA_FIERY_SOUL has no with_stat row for effect_stat tooltips (live rank 4 +28 AS and +2.5% MS = 250 bp; dotaoss None)"]
fn lina_fiery_soul_has_a_stat_row_for_its_speed() {
    let row = effect_stat(Ef::LINA_FIERY_SOUL, &Laying::unbonused(3));
    assert_eq!(
        row.map(|s| (s.delta.attack_speed, s.delta.move_speed_bp)),
        Some((28, 250))
    );
}
