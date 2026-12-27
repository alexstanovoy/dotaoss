//! What Storm Spirit's client is told, read off live Dota 7.42a (build 7029).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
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

#[test]
#[ignore = "pv3 RED: Electric Rave has no effect_stat row for its +40 attack speed bonus (stock: Some(40); dotaoss: None)"]
fn electric_rave_tells_its_attack_speed_bonus() {
    let (mut s, [storm, _]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(15)
            .learn(Ab::OVERLOAD, 4)
            .shard(),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .passive()
    .build();
    let base_as = s.view(storm).attack_speed;
    s.hero(storm).cast(Ab::OVERLOAD).until_cast();
    s.advance(100.ms());
    // Control: Electric Rave is active and grants +40 attack speed in the simulation.
    assert!(s.view(storm).has_effect(Ef::ELECTRIC_RAVE));
    assert_eq!(
        s.view(storm).attack_speed - base_as,
        dotaoss_proto::Fixed::from_int(40)
    );
    // Stock `AbilityValues`: shard_attack_speed_bonus 40.
    assert_eq!(
        effect_stat(Ef::ELECTRIC_RAVE, &Laying::unbonused(3)).map(|st| st.delta.attack_speed),
        Some(40)
    );
}
