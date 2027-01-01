//! What Storm Spirit's client is told, read off live Dota 7.42a (build 7029).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, EventKind, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Checkpoint, DurationExt, Seat, SeatHandle, TestServer, arena_east};

/// Live reads 8 charges at level 25, one for every third level.
#[test]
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

#[test]
fn ball_lightning_damage_attribution_matches_live_and_replay_views() {
    use dotaoss_proto::{EventKind, Inflictor, ItemId, Team};
    use dotaoss_testkit::arena_east;

    let (mut s, [storm, foe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(18)
            .learn(Ab::BALL_LIGHTNING, 3),
        Seat::dire(HeroId::SVEN)
            .east(600)
            .level(18)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .with_fog()
    .with_spectator()
    .with_replay_parity()
    .build();
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::BALL_LIGHTNING, arena_east(800))
        .until_effect(storm, Ef::BALL_LIGHTNING);
    s.wait_effect_end(storm, Ef::BALL_LIGHTNING);
    s.advance(100.ms());

    let storm_id = s
        .entity_of(foe, storm)
        .expect("Dire sees Storm Spirit after Ball Lightning lands");
    let is_storm_ball_damage = |ev: &EventKind| {
        matches!(
            ev,
            EventKind::Damaged {
                source: Some(src),
                inflictor: Some(Inflictor::Ability(Ab::BALL_LIGHTNING)),
                ..
            } if *src == storm_id
        )
    };
    let live_damaged: Vec<_> = s
        .events_for(foe)
        .since(mark)
        .all()
        .filter(|ev| matches!(ev.kind, EventKind::Damaged { .. }))
        .map(|ev| ev.kind.clone())
        .collect();
    assert!(
        live_damaged.iter().any(is_storm_ball_damage),
        "Dire live events must attribute Ball Lightning damage to Storm Spirit ({storm_id:?}), saw: {live_damaged:?}"
    );
    let replay_damaged: Vec<_> = s
        .project_replay_events(Team::Dire)
        .into_iter()
        .filter(|ev| matches!(ev.kind, EventKind::Damaged { .. }))
        .map(|ev| ev.kind)
        .collect();
    assert!(
        replay_damaged.iter().any(is_storm_ball_damage),
        "Dire replay events must attribute Ball Lightning damage to Storm Spirit ({storm_id:?}), saw: {replay_damaged:?}"
    );
    s.assert_replay_parity_since(Team::Dire, mark);
    s.assert_replay_parity_since(Team::Radiant, mark);
}

/// How many zones of `inflictor` `viewer` sees.
fn zones(s: &TestServer, viewer: SeatHandle, inflictor: Inflictor) -> usize {
    s.view_of(viewer)
        .ground_zones
        .iter()
        .filter(|zone| zone.inflictor == inflictor)
        .count()
}

/// How often `viewer` was told since `start` that `ability` landed somewhere.
fn landings(s: &TestServer, viewer: SeatHandle, start: Checkpoint, ability: Ab) -> usize {
    s.events_for(viewer)
        .since(start)
        .raw()
        .iter()
        .filter(|told| {
            matches!(told.kind, EventKind::Landed { inflictor, .. }
                if inflictor == Inflictor::Ability(ability))
        })
        .count()
}

#[test]
#[ignore = "pv3 RED: no client is shown a Static Remnant or where it bursts"]
fn a_static_remnant_is_a_zone_until_it_bursts() {
    let (mut s, [storm, foe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(10)
            .learn(Ab::STATIC_REMNANT, 4),
        Seat::dire(HeroId::AXE).east(900).item("item_heart"),
    ])
    .passive()
    .build();
    let start = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::STATIC_REMNANT, arena_east(0))
        .until_cast();
    s.advance(1.s());
    let remnant = Inflictor::Ability(Ab::STATIC_REMNANT);
    for viewer in [storm, foe] {
        assert_eq!(zones(&s, viewer, remnant), 1);
    }
    s.hero(foe).at(arena_east(150));
    s.advance(300.ms());
    assert_eq!(zones(&s, storm, remnant), 0);
    assert_eq!(landings(&s, storm, start, Ab::STATIC_REMNANT), 1);
}
