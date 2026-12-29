//! What the client is told about Sand King: the reach of his abilities. `observe()` does not see
//! it, so every value below was read off live Dota 7029 (`GetEffectiveCastRange`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
fn burrowstrike_reach_follows_its_rank() {
    let reach = [1, 2, 3, 4].map(|rank| {
        let (s, [sand_king, _]) = duel(
            Seat::rad(Hero::SAND_KING)
                .level(7)
                .learn(Ab::BURROWSTRIKE, rank),
            dire(Hero::SVEN, 600),
        );
        s.view(sand_king).ability_range(Ab::BURROWSTRIKE)
    });
    assert_eq!(reach, [550, 625, 700, 775]);
}

#[test]
#[ignore = "pv3 RED: Burrowstrike 0.52s knock-up does not populate UnitView.forced airborne height: live lifts victim +213.7u above ground, dotaoss forced is None"]
fn burrowstrike_knockup_marks_target_airborne_in_forced_movement() {
    // Live Dota 7029 lifts Burrowstrike victims +213.7u above ground during the 0.52s knock-up.
    let (mut s, [sk, foe]) = duel(
        Seat::rad(Hero::SAND_KING)
            .level(7)
            .learn(Ab::BURROWSTRIKE, 4),
        dire(Hero::SVEN, 250),
    );
    s.hero(sk)
        .cast_on(Ab::BURROWSTRIKE, arena_east(500))
        .until_cast();
    s.advance(100.ms());
    // Control: Burrowstrike has struck and stunned Sven.
    assert!(s.view(foe).has_effect(Ef::BURROWSTRIKE_STUN));
    let forced = s.view(foe).forced;
    assert!(
        forced.is_some_and(|f| f.height > Fixed::ZERO),
        "expected airborne forced movement during Burrowstrike knock-up, got {forced:?}"
    );
}

#[test]
fn sand_storm_publishes_its_area_in_ground_zones() {
    // Live Dota 7029 creates a visible 700-radius storm centered where Sand Storm was cast.
    let (mut s, [sk, foe]) = duel(
        Seat::rad(Hero::SAND_KING).level(7).learn(Ab::SAND_STORM, 4),
        dire(Hero::SVEN, 250),
    );
    let m = s.checkpoint();
    s.hero(sk).cast(Ab::SAND_STORM).until_cast();
    s.advance(400.ms());
    // Control: Sand Storm is active and damaging Sven inside its area.
    assert!(s.view(sk).has_effect(Ef::SAND_STORM));
    assert!(s.events_for(sk).since(m).damaged(foe).total() > 0);
    let zones: Vec<_> = s
        .view_of(sk)
        .ground_zones
        .iter()
        .filter(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(Ab::SAND_STORM))
        .map(|z| (z.at, z.shape))
        .collect();
    assert_eq!(
        zones,
        [(ARENA_WEST, dotaoss_proto::ZoneShape::Circle { radius: 700 })]
    );
}

#[test]
fn sand_storm_ground_zone_clears_when_storm_ends_early() {
    let (mut s, [sk, _foe]) = duel(
        Seat::rad(Hero::SAND_KING).level(7).learn(Ab::SAND_STORM, 4),
        dire(Hero::SVEN, 250),
    );
    s.hero(sk).cast(Ab::SAND_STORM).until_cast();
    s.advance(150.ms());
    assert!(
        s.view_of(sk)
            .ground_zones
            .iter()
            .any(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(Ab::SAND_STORM)),
        "active Sand Storm must publish a ground zone"
    );

    // Leaving Sand Storm ends the storm early and must immediately clear its ground zone.
    s.hero(sk).at(arena_east(1200)).hold();
    s.advance(150.ms());
    assert!(!s.view(sk).has_effect(Ef::SAND_STORM));
    assert!(
        !s.view_of(sk)
            .ground_zones
            .iter()
            .any(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(Ab::SAND_STORM)),
        "ended Sand Storm must remove its published ground zone"
    );
}
