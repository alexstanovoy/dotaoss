//! What Storm Spirit's client is told, read off live Dota 7.42a (build 7029) with
//! `GetStackCount`.

use dotaoss_proto::{EffectId as Ef, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// Live reads 8 charges at level 25, one for every third level.
#[test]
#[ignore = "pv3 RED: Galvanized tells no count: live reads 8 at level 25, dotaoss none"]
fn galvanized_counts_a_charge_for_every_third_level() {
    let (mut s, [storm, _]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT).level(25),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    // Control: the innate is on him.
    assert!(s.view(storm).has_effect(Ef::GALVANIZED));
    assert_eq!(s.view(storm).effect_stacks(Ef::GALVANIZED), Some(8));
}
