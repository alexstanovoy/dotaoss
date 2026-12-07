//! Runes on the Dota 7.42a map: spawn schedules (horn Bounties, 2:00/4:00 Water, 4:00+ jungle
//! Bounties, 6:00+ Power rotation, Solo Mid offset), fog/event privacy, pickup/attack orders,
//! per-rune effects (Water, Bounty, Haste, Amplify Damage, Arcane, Regeneration, Invisibility &
//! Disguise, Shield, Illusion), cheat spawning, and stacked-Bounty ring geometry.

use std::collections::{BTreeSet, HashSet};

use bota_core::{DOTA_ID, POWER_ROTATION, RUNE_SPACING, map_of, rules};
use bota_proto::{
    AbilityId, Cheat, DamageKind, EffectId, EntityId, EventKind, HeroId, ModifierSpec,
    ObjectiveSet, Order, RejectReason, RulePreset, RuneKind, RuneSet, RuneView, StatusFlags,
    Target, Team, UnitKind, Vec2,
};
use bota_testkit::{SeatHandle, SeatSpec, TestServer, ms, secs};

const RIVER_TOP: usize = 0;
const RIVER_BOT: usize = 1;
const DIRE_JUNGLE: usize = 2;
const RADIANT_JUNGLE: usize = 3;

fn spots() -> [Vec2; 4] {
    let spots = map_of(DOTA_ID).rune_spots;
    std::array::from_fn(|at| spots[at].at)
}

fn rune_duel() -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .with_spectator()
        .rule(|r| {
            r.runes = RuneSet::ALL;
            r.objectives = ObjectiveSet::NONE;
        })
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build()
}

/// Jumps to 1 second before `minute:00` and steps across the minute mark, returning all spectator
/// `RuneSpawned` events emitted while crossing the mark.
fn cross_minute(s: &mut TestServer, minute: u32) -> Vec<(RuneKind, Vec2)> {
    let target = (minute * 60) as i32;
    let prev_events = s.spectator().recent_events().len();
    if minute == 0 {
        s.start_game();
    } else {
        s.set_game_time(minute * 60 - 1);
        s.wait_for_game_clock(target, secs(3.0));
    }
    s.spectator()
        .recent_events()
        .iter()
        .skip(prev_events)
        .filter_map(|e| match e.kind {
            EventKind::RuneSpawned { kind, at } => Some((kind, at)),
            _ => None,
        })
        .collect()
}

/// Spawns `kind` at `RIVER_TOP`, places `taker` on it, orders `Take`, and waits until `RuneActivated`.
fn setup_and_take_rune(kind: RuneKind) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [rad, dire]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.hero(rad).at(spot);
    s.spawn_rune(kind, spot);
    let rune_id = s
        .view_of(rad)
        .rune_of_kind(kind)
        .expect("rune visible to taker")
        .id;
    let mark = s.checkpoint();
    s.hero(rad).take(Target::Unit(rune_id));
    s.wait_until(secs(2.0), "rune activated", |s| {
        s.events_for(rad).since(mark).all().any(|e| {
            matches!(
                e.kind,
                EventKind::RuneActivated {
                    kind: got,
                    bottled: false,
                    ..
                } if got == kind
            )
        })
    });
    assert!(s.full_view().as_view().runes.is_empty(), "rune is gone");
    (s, [rad, dire])
}

/// Returns whether `at` lies `units` from `origin` within 1 unit of rounding.
fn about(origin: Vec2, at: Vec2, units: i32) -> bool {
    let d2 = origin.distance_squared(at);
    rules::units(units - 1).squared_raw() <= d2 && d2 <= rules::units(units + 1).squared_raw()
}

/// Returns whether every pair of positions is at least `RUNE_SPACING` apart.
fn spaced(positions: &[Vec2]) -> bool {
    let least = rules::units(RUNE_SPACING).squared_raw();
    positions.iter().enumerate().all(|(i, a)| {
        positions[i + 1..]
            .iter()
            .all(|b| a.distance_squared(*b) >= least)
    })
}

fn runes_near(s: &TestServer, origin: Vec2) -> Vec<RuneView> {
    s.full_view()
        .as_view()
        .runes
        .iter()
        .copied()
        .filter(|r| r.pos.within(origin, rules::units(250)))
        .collect()
}

fn seat_spec_for(team: Team, hero: HeroId) -> SeatSpec {
    match team {
        Team::Radiant => SeatSpec::radiant(hero),
        Team::Dire => SeatSpec::dire(hero),
        _ => unreachable!(),
    }
}

fn assert_spawn_audience(team: Team, kind: RuneKind, spot: usize, minute: u32) {
    let other_team = if team == Team::Radiant {
        Team::Dire
    } else {
        Team::Radiant
    };
    let spot = if kind == RuneKind::Bounty && team == Team::Dire {
        DIRE_JUNGLE
    } else {
        spot
    };
    let at = spots()[spot];
    let (mut s, [viewer, other]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .with_spectator()
        .rule(|r| {
            r.runes = RuneSet::ALL;
            r.objectives = ObjectiveSet::NONE;
        })
        .seats([
            seat_spec_for(team, HeroId::SHADOW_FIEND).at(at + Vec2::from_ints(200, 0)),
            seat_spec_for(other_team, HeroId::SHADOW_FIEND),
        ])
        .build();

    let mark = s.checkpoint();
    let spec_spawns = cross_minute(&mut s, minute);
    let names_rune = |e: &EventKind| matches!(e, EventKind::RuneSpawned { kind: got, at: where_ } if *got == kind && *where_ == at);

    assert!(
        s.view_of(viewer)
            .as_view()
            .runes
            .iter()
            .any(|r| r.kind == kind && r.pos == at),
        "watcher sees spawned rune in snapshot"
    );
    assert!(
        !s.view_of(other).as_view().runes.iter().any(|r| r.pos == at),
        "snapshot keeps the hidden rune private"
    );
    assert!(
        s.events_for(viewer)
            .since(mark)
            .all()
            .any(|e| names_rune(&e.kind)),
        "the side with vision hears the spawn"
    );
    assert!(
        !s.events_for(other)
            .since(mark)
            .all()
            .any(|e| names_rune(&e.kind)),
        "a hidden rune's kind and position must not leak in its spawn event"
    );
    assert!(
        spec_spawns.contains(&(kind, at)),
        "the omniscient spectator keeps the event"
    );
}

#[test]
fn rune_spawn_events_follow_the_same_vision_as_rune_snapshots() {
    for team in [Team::Radiant, Team::Dire] {
        for (kind, spot, minute) in [
            (RuneKind::Water, RIVER_TOP, 2),
            (RuneKind::Bounty, RADIANT_JUNGLE, 4),
        ] {
            assert_spawn_audience(team, kind, spot, minute);
        }
    }
}

#[test]
fn rune_denial_audience_follows_the_spot_and_always_tells_the_attacker() {
    let at = spots()[RIVER_TOP];
    for side in [Team::Radiant, Team::Dire] {
        let other_side = if side == Team::Radiant {
            Team::Dire
        } else {
            Team::Radiant
        };
        for (spot_seen, attacker_seen) in [(false, false), (true, true), (true, false)] {
            let (mut s, [attacker, watcher]) = TestServer::builder()
                .map(DOTA_ID)
                .no_creeps()
                .with_fog()
                .with_spectator()
                .rule(|r| {
                    r.runes = RuneSet::ALL;
                    r.objectives = ObjectiveSet::NONE;
                })
                .seats([
                    seat_spec_for(side, HeroId::SHADOW_FIEND).at(at + Vec2::from_ints(-400, 0)),
                    seat_spec_for(other_side, HeroId::SHADOW_FIEND),
                ])
                .build();
            if spot_seen {
                let distance = if attacker_seen { 400 } else { 600 };
                s.hero(watcher).at(at + Vec2::from_ints(distance, 0));
            }
            if spot_seen && !attacker_seen {
                s.time_of_day(true);
            }
            s.spawn_rune(RuneKind::Haste, at);
            s.advance(ms(100));

            assert_eq!(!s.view_of(watcher).as_view().runes.is_empty(), spot_seen);
            assert_eq!(
                s.entity_of(watcher, attacker).is_some(),
                attacker_seen,
                "fixture distinguishes the rune spot from its attacker"
            );

            let rune_id = s
                .view_of(attacker)
                .rune_of_kind(RuneKind::Haste)
                .expect("attacker sees rune")
                .id;
            let mark = s.checkpoint();
            let prev_spec = s.spectator().recent_events().len();
            s.hero(attacker).attack(Target::Unit(rune_id));
            s.wait_until(secs(3.0), "attack destroys rune", |s| {
                s.full_view().as_view().runes.is_empty()
            });

            let denied = |e: &EventKind| {
                matches!(
                    e,
                    EventKind::RuneDenied {
                        kind: RuneKind::Haste,
                        ..
                    }
                )
            };
            assert!(
                s.events_for(attacker)
                    .since(mark)
                    .all()
                    .any(|e| denied(&e.kind)),
                "attacker always hears denial"
            );
            assert_eq!(
                s.events_for(watcher)
                    .since(mark)
                    .all()
                    .any(|e| denied(&e.kind)),
                spot_seen && attacker_seen,
                "other side must see both spot and attacker before learning denial"
            );
            assert!(
                s.spectator()
                    .recent_events()
                    .iter()
                    .skip(prev_spec)
                    .any(|e| denied(&e.kind)),
                "spectator hears denial"
            );
        }
    }
}

#[test]
fn the_horn_brings_a_bounty_rune_to_each_of_the_four_spots() {
    let (mut s, _) = rune_duel();
    s.advance(secs(1.0));
    assert!(
        s.full_view().as_view().runes.is_empty(),
        "nothing before the horn"
    );

    let mut got = cross_minute(&mut s, 0);
    got.sort();
    let mut want: Vec<(RuneKind, Vec2)> = spots()
        .into_iter()
        .map(|at| (RuneKind::Bounty, at))
        .collect();
    want.sort();
    assert_eq!(got, want, "the river pair and the jungle's");
    let gold: Vec<Option<i32>> = s
        .full_view()
        .as_view()
        .runes
        .iter()
        .map(|r| r.gold)
        .collect();
    assert_eq!(gold, vec![Some(40); 4], "worth forty gold at the horn");
}

#[test]
fn water_comes_at_two_and_four_minutes_to_both_river_spots_and_goes_with_the_next_river_spawn() {
    let (mut s, _) = rune_duel();
    let river = [spots()[RIVER_TOP], spots()[RIVER_BOT]];
    for minute in [2, 4] {
        s.set_game_time(minute * 60 - 2);
        s.advance(ms(500));
        assert!(
            s.full_view()
                .as_view()
                .runes
                .iter()
                .all(|r| minute != 2 || r.kind != RuneKind::Water),
            "no water before {minute}:00"
        );
        let spawns = cross_minute(&mut s, minute);
        let water: Vec<Vec2> = spawns
            .into_iter()
            .filter(|(kind, _)| *kind == RuneKind::Water)
            .map(|(_, at)| at)
            .collect();
        assert_eq!(water.len(), 2, "two Water Runes at {minute}:00");
        for at in river {
            assert!(water.contains(&at), "one at each river spot");
        }
    }
    assert_eq!(
        s.full_view()
            .as_view()
            .runes
            .iter()
            .filter(|r| r.kind == RuneKind::Water)
            .count(),
        2,
        "the Water Runes of 2:00 went with those of 4:00"
    );
    let spawns6 = cross_minute(&mut s, 6);
    assert!(
        s.full_view()
            .as_view()
            .runes
            .iter()
            .all(|r| r.kind != RuneKind::Water),
        "Water Runes expire at 6:00"
    );
    assert!(
        spawns6.iter().all(|(kind, _)| *kind != RuneKind::Water),
        "Water Runes are no longer created"
    );
}

#[test]
fn the_first_water_spawn_replaces_opening_river_bounties_and_keeps_jungle_bounties() {
    let (mut s, _) = rune_duel();
    cross_minute(&mut s, 0);
    let opening: Vec<RuneView> = s.full_view().as_view().runes.clone();
    assert_eq!(opening.len(), 4);

    s.set_game_time(118);
    s.advance(ms(500));
    assert_eq!(
        s.full_view().as_view().runes,
        opening,
        "opening runes remain until the turnover"
    );

    cross_minute(&mut s, 2);
    let next = &s.full_view().as_view().runes;
    let river = [spots()[RIVER_TOP], spots()[RIVER_BOT]];
    for rune in opening {
        let on_river = river.contains(&rune.pos);
        assert_eq!(
            next.iter().any(|r| r.id == rune.id),
            !on_river,
            "river spawners replace opening bounties; jungle spawners retain them"
        );
    }
    assert_eq!(next.iter().filter(|r| r.kind == RuneKind::Water).count(), 2);
    assert_eq!(
        next.iter().filter(|r| r.kind == RuneKind::Bounty).count(),
        2
    );
}

#[test]
fn bounty_runes_come_to_the_jungles_every_four_minutes_worth_six_more_each_time_and_never_go() {
    let (mut s, _) = rune_duel();
    cross_minute(&mut s, 0);
    // Clear opening river bounties via the 2:00 turnover, matching natural game progression.
    cross_minute(&mut s, 2);
    let jungle = [spots()[DIRE_JUNGLE], spots()[RADIANT_JUNGLE]];
    for (minute, gold) in [(4, 46), (8, 52), (12, 58)] {
        let before: BTreeSet<EntityId> =
            s.full_view().as_view().runes.iter().map(|r| r.id).collect();
        let spawns = cross_minute(&mut s, minute);
        let got: Vec<Vec2> = spawns
            .into_iter()
            .filter(|(kind, _)| *kind == RuneKind::Bounty)
            .map(|(_, at)| at)
            .collect();
        assert_eq!(got.len(), jungle.len());
        for origin in jungle {
            assert_eq!(
                got.iter()
                    .filter(|at| at.within(origin, rules::units(200)))
                    .count(),
                1,
                "a new Bounty Rune beside each jungle spawner at {minute}:00"
            );
        }
        let worth: Vec<i32> = s
            .full_view()
            .as_view()
            .runes
            .iter()
            .filter(|r| r.pos.within(jungle[0], rules::units(200)) && !before.contains(&r.id))
            .filter_map(|r| r.gold)
            .collect();
        assert_eq!(worth, [gold], "the new rune is worth {gold} gold");
    }
    assert_eq!(
        runes_near(&s, jungle[0]).len(),
        4,
        "opening bounty and the three since all persist"
    );
    let at_river = s
        .full_view()
        .as_view()
        .runes
        .iter()
        .filter(|r| r.pos == spots()[RIVER_TOP] && r.kind == RuneKind::Bounty)
        .count();
    assert_eq!(at_river, 0, "the river replaces its opening pair");
}

#[test]
fn a_power_rune_comes_every_two_minutes_from_six_to_a_river_spot_and_never_repeats_in_a_cycle() {
    let (mut s, _) = rune_duel();
    let river = [spots()[RIVER_TOP], spots()[RIVER_BOT]];
    s.set_game_time(5 * 60 + 55);
    s.advance(secs(2.0));
    assert!(
        s.full_view()
            .as_view()
            .runes
            .iter()
            .all(|r| !r.kind.is_power()),
        "no power rune before six minutes"
    );

    let mut kinds = Vec::new();
    for round in 0..21 {
        let spawns = cross_minute(&mut s, 6 + 2 * round);
        let power: Vec<(RuneKind, Vec2)> = spawns
            .into_iter()
            .filter(|(kind, _)| kind.is_power())
            .collect();
        assert_eq!(power.len(), 1, "one power rune at {}:00", 6 + 2 * round);
        assert!(river.contains(&power[0].1), "at a river spot");
        let lone_count = s
            .full_view()
            .as_view()
            .runes
            .iter()
            .filter(|r| r.kind.is_power())
            .count();
        assert_eq!(lone_count, 1, "the last power rune went");
        kinds.push(power[0].0);
    }
    let cycle_len = POWER_ROTATION.iter().count();
    for cycle in kinds.chunks(cycle_len) {
        let mut seen = RuneSet::NONE;
        for kind in cycle {
            assert!(!seen.has(*kind), "{kind:?} twice in a cycle: {kinds:?}");
            seen = seen.with(*kind);
        }
        assert_eq!(
            seen.bits, POWER_ROTATION.bits,
            "all {cycle_len} kinds in a cycle"
        );
    }
    assert_ne!(
        kinds[cycle_len - 1],
        kinds[cycle_len],
        "a new cycle never opens with the last"
    );
}

#[test]
fn both_river_spots_get_power_runes_over_a_match() {
    let (mut s, _) = rune_duel();
    let mut at_spots = HashSet::new();
    for round in 0..14 {
        let spawns = cross_minute(&mut s, 6 + 2 * round);
        at_spots.extend(
            spawns
                .into_iter()
                .filter(|(kind, _)| kind.is_power())
                .map(|(_, at)| at),
        );
    }
    assert_eq!(at_spots.len(), 2, "drawn between the two river spots");
}

#[test]
fn an_illusion_rune_spawns_from_the_river_alongside_every_other_power_kind() {
    let (mut s, _) = rune_duel();
    let mut power = Vec::new();
    for round in 0..28 {
        let spawns = cross_minute(&mut s, 6 + 2 * round);
        power.extend(
            spawns
                .into_iter()
                .map(|(kind, _)| kind)
                .filter(|kind| kind.is_power()),
        );
    }
    assert_eq!(
        power.len(),
        28,
        "a power rune every two minutes, six to sixty"
    );
    for kind in [
        RuneKind::Haste,
        RuneKind::AmplifyDamage,
        RuneKind::Arcane,
        RuneKind::Regeneration,
        RuneKind::Invisibility,
        RuneKind::Shield,
        RuneKind::Illusion,
    ] {
        assert!(power.contains(&kind), "{kind:?} spawns: {power:?}");
    }
}

#[test]
fn solo_mid_asked_for_runes_skips_the_first_events_and_plays_the_rest_of_the_schedule() {
    let (mut s, _) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .with_spectator()
        .rule(|r| {
            r.runes = RuneSet::ALL;
            r.objectives = ObjectiveSet::NONE;
        })
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    assert!(
        cross_minute(&mut s, 0).is_empty(),
        "first rune does not spawn"
    );
    assert!(
        cross_minute(&mut s, 2).is_empty(),
        "nor does the 2:00 Water event"
    );
    let four = cross_minute(&mut s, 4);
    let count_kind =
        |spawns: &[(RuneKind, Vec2)], kind| spawns.iter().filter(|(k, _)| *k == kind).count();
    assert_eq!(
        count_kind(&four, RuneKind::Water),
        2,
        "water at 4:00 at both river spots"
    );
    assert_eq!(
        count_kind(&four, RuneKind::Bounty),
        2,
        "and the jungles' first bounties"
    );
    let six = cross_minute(&mut s, 6);
    assert_eq!(six.len(), 1, "a power rune at 6:00");
    assert!(
        s.full_view()
            .as_view()
            .runes
            .iter()
            .all(|r| r.kind != RuneKind::Water),
        "4:00 water went with 6:00 river turn"
    );
    assert_eq!(
        cross_minute(&mut s, 8).len(),
        3,
        "a power rune and the two next bounties at 8:00"
    );

    // Default Solo Mid (without asking for runes) spawns none.
    let (mut plain, _) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert!(cross_minute(&mut plain, 4).is_empty());
    assert!(cross_minute(&mut plain, 6).is_empty());
}

#[test]
fn the_full_map_plays_its_first_events_the_horns_bounties_and_the_water_of_two_minutes() {
    let (mut s, _) = rune_duel();
    assert_eq!(cross_minute(&mut s, 0).len(), 4);
    assert_eq!(
        cross_minute(&mut s, 2)
            .iter()
            .filter(|(kind, _)| *kind == RuneKind::Water)
            .count(),
        2
    );
}

#[test]
fn a_hero_standing_on_a_rune_takes_nothing_unasked() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Haste, spot);
    s.hero(rad).at(spot);
    let mark = s.checkpoint();
    s.advance(secs(5.0));
    assert_eq!(s.full_view().as_view().runes.len(), 1, "rune still lies");
    assert!(!s.view(rad).has_effect(EffectId::RUNE_HASTE));
    assert!(
        !s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::RuneActivated { .. })),
        "no pickup event"
    );
}

#[test]
fn an_ordered_hero_takes_a_rune_from_within_150_units_and_a_courier_never_does() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Haste, spot);
    let courier = s.courier(rad).expect("Radiant courier");
    s.unit(courier).at(spot);
    s.advance(ms(200));
    assert_eq!(
        s.full_view().as_view().runes.len(),
        1,
        "courier takes no rune"
    );

    let rune_id = s
        .view_of(rad)
        .rune_of_kind(RuneKind::Haste)
        .expect("courier grants vision of rune")
        .id;
    s.unit(courier)
        .try_order(Order::Take {
            target: Target::Unit(rune_id),
        })
        .expect_rejected(RejectReason::WrongTargetKind);

    let reach = Vec2::from_ints(spot.x.to_int() + 140, spot.y.to_int());
    s.hero(rad).at(reach);
    s.hero(rad).take(Target::Unit(rune_id));
    s.wait_until(secs(1.0), "hero takes rune from 140u", |s| {
        s.full_view().as_view().runes.is_empty()
    });
    assert!(s.view(rad).has_effect(EffectId::RUNE_HASTE));
}

#[test]
fn an_order_to_take_a_rune_walks_the_hero_to_it() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    let away = Vec2::from_ints(spot.x.to_int() - 600, spot.y.to_int());
    s.spawn_rune(RuneKind::Arcane, spot);
    s.hero(rad).at(away);
    s.advance(ms(100));
    let rune_id = s
        .view_of(rad)
        .rune_of_kind(RuneKind::Arcane)
        .expect("hero sees rune from 600 away")
        .id;
    let start = s.game_time();
    s.hero(rad).take(Target::Unit(rune_id));
    s.wait_until(secs(6.0), "hero walks to Arcane rune", |s| {
        s.full_view().as_view().runes.is_empty()
    });
    let elapsed = s.game_time() - start;
    assert!(s.view(rad).has_effect(EffectId::RUNE_ARCANE));
    assert!(
        elapsed > ms(700),
        "it took a walk, not a blink: {elapsed:?}"
    );
}

#[test]
fn only_a_hero_may_be_ordered_to_take_a_rune() {
    let (mut s, [rad, dire]) = rune_duel();
    let spot = spots()[RIVER_BOT];
    s.spawn_rune(RuneKind::Arcane, spot);
    let courier = s.courier(rad).expect("Radiant courier");
    s.unit(courier).at(spot);
    s.hero(dire).at(spot);
    s.advance(ms(100));
    let rune_id = s
        .view_of(rad)
        .rune_of_kind(RuneKind::Arcane)
        .expect("rune visible via courier")
        .id;
    s.unit(courier)
        .try_order(Order::Take {
            target: Target::Unit(rune_id),
        })
        .expect_rejected(RejectReason::WrongTargetKind);
}

#[test]
fn an_attack_order_destroys_a_rune_for_neither_a_last_hit_nor_a_deny() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    let away = Vec2::from_ints(spot.x.to_int() - 500, spot.y.to_int());
    s.spawn_rune(RuneKind::Haste, spot);
    s.hero(rad).at(away);
    s.advance(ms(100));
    let rune_id = s
        .view_of(rad)
        .rune_of_kind(RuneKind::Haste)
        .expect("rune visible")
        .id;
    let mark = s.checkpoint();
    s.hero(rad).attack(Target::Unit(rune_id));
    s.wait_until(secs(6.0), "rune destroyed by attack", |s| {
        s.full_view().as_view().runes.is_empty()
    });
    assert!(
        s.events_for(rad).since(mark).all().any(|e| matches!(
            e.kind,
            EventKind::RuneDenied {
                kind: RuneKind::Haste,
                ..
            }
        )),
        "RuneDenied event emitted"
    );
    assert!(!s.view(rad).has_effect(EffectId::RUNE_HASTE));
    let cs = s.player(rad).creep_score.expect("creep score");
    assert_eq!(cs.last_hits, 0);
    assert_eq!(cs.denies, 0);
}

#[test]
fn a_fogged_rune_is_not_told_to_the_side_that_cannot_see_it() {
    let (mut s, [rad, dire]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Shield, spot);
    s.advance(ms(100));
    assert!(s.view_of(rad).as_view().runes.is_empty());
    assert!(s.view_of(dire).as_view().runes.is_empty());
    assert_eq!(s.full_view().as_view().runes.len(), 1);

    s.hero(dire)
        .at(Vec2::from_ints(spot.x.to_int() + 700, spot.y.to_int()));
    s.advance(ms(100));
    assert_eq!(
        s.view_of(dire).as_view().runes.len(),
        1,
        "seen from 700 away"
    );
    assert!(s.view_of(rad).as_view().runes.is_empty());
}

#[test]
fn a_water_rune_mends_forty_health_and_eighty_mana_at_once() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.hero(rad).at(spot).set_pools(50, 50);
    s.spawn_rune(RuneKind::Water, spot);
    let rune_id = s.view_of(rad).rune_of_kind(RuneKind::Water).unwrap().id;
    let rad_id = s.view(rad).id;
    let mark = s.checkpoint();
    s.hero(rad).take(Target::Unit(rune_id));
    s.wait_until(secs(1.0), "water rune taken", |s| {
        s.full_view().as_view().runes.is_empty()
    });
    let mended: Vec<(i32, i32)> = s
        .events_for(rad)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                target,
                amount,
                mana,
                ..
            } if target == rad_id => Some((amount, mana)),
            _ => None,
        })
        .collect();
    assert_eq!(mended, [(40, 80)], "forty health and eighty mana at once");
}

#[test]
fn a_bounty_rune_pays_every_hero_of_the_side_that_takes_it_and_nobody_else() {
    let (mut s, [r0, r1, d0]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .rule(|r| {
            r.runes = RuneSet::ALL;
            r.objectives = ObjectiveSet::NONE;
        })
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    cross_minute(&mut s, 8);
    let jungle = spots()[RADIANT_JUNGLE];
    let fresh_gold = runes_near(&s, jungle).into_iter().map(|r| r.gold).max();
    assert_eq!(fresh_gold, Some(Some(52)));

    s.hero(r0).at(jungle).apply_modifier(
        r0,
        ModifierSpec {
            gold_income: 20_000,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    s.advance(ms(50));

    let before_gold = [
        s.player(r0).gold(),
        s.player(r1).gold(),
        s.player(d0).gold(),
    ];
    let before_nw = [
        s.player(r0).current_net_worth.expect("net worth"),
        s.player(r1).current_net_worth.expect("net worth"),
        s.player(d0).current_net_worth.expect("net worth"),
    ];
    let before_unrel = [
        s.player(r0).unreliable_gold(),
        s.player(r1).unreliable_gold(),
        s.player(d0).unreliable_gold(),
    ];

    let rune_id = s
        .view_of(r0)
        .as_view()
        .runes
        .iter()
        .find(|r| r.gold == Some(52) && r.pos.within(jungle, rules::units(200)))
        .expect("fresh 52g bounty visible")
        .id;
    s.hero(r0).take(Target::Unit(rune_id));
    s.wait_until(secs(1.0), "8:00 bounty taken", |s| {
        !s.view_of(r0)
            .as_view()
            .runes
            .iter()
            .any(|r| r.id == rune_id)
    });

    let paid = [
        s.player(r0).gold() - before_gold[0],
        s.player(r1).gold() - before_gold[1],
        s.player(d0).gold() - before_gold[2],
    ];
    let passive = paid[2];
    assert_eq!(paid[0] - passive, 52, "taker is paid 52");
    assert_eq!(paid[1] - passive, 52, "ally is paid 52 wherever it stands");
    assert_eq!(s.player(r0).unreliable_gold(), before_unrel[0]);
    assert_eq!(s.player(r1).unreliable_gold(), before_unrel[1]);
    assert_eq!(s.player(d0).unreliable_gold(), before_unrel[2]);

    let worth_gain = [
        s.player(r0).current_net_worth.expect("net worth") - before_nw[0],
        s.player(r1).current_net_worth.expect("net worth") - before_nw[1],
        s.player(d0).current_net_worth.expect("net worth") - before_nw[2],
    ];
    assert_eq!(
        worth_gain[0] - worth_gain[2],
        52,
        "bounty counts toward net worth"
    );
}

#[test]
fn a_haste_rune_sets_the_speed_to_550_for_22_seconds_and_nothing_slows_below_it() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Haste);
    let spot = s.view(rad).pos;
    assert_eq!(s.view(rad).move_speed.to_int(), 550);
    // Apply a real in-game slow (Diffusal Blade Inhibit, 80% slow) while Haste is active.
    s.hero(dire)
        .at(spot + Vec2::from_ints(300, 0))
        .hold()
        .item("item_diffusal_blade");
    s.hero(dire)
        .use_item_on("item_diffusal_blade", rad)
        .until_cast_within(secs(2.0));
    s.advance(ms(100));
    assert_eq!(
        s.view(rad).move_speed.to_int(),
        550,
        "a strong slow cannot take speed below 550 under Haste"
    );
    s.hero(dire).at(spots()[DIRE_JUNGLE]);
    s.wait_for_effect_end(rad, EffectId::RUNE_HASTE, secs(23.0));
    assert_eq!(
        s.view(rad).move_speed.to_int(),
        305,
        "Shadow Fiend's own speed once Haste ends"
    );
}

#[test]
fn an_amplify_damage_rune_adds_eighty_percent_of_base_damage_and_fifteen_percent_spell_amp() {
    let (mut s, [rad, dire]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.hero(rad)
        .at(spot)
        .level(1)
        .learn(AbilityId::RAZE_NEAR, 1)
        .refresh_hero(true, true);
    s.hero(dire)
        .at(spot + Vec2::from_ints(180, 0))
        .invulnerable(false);
    let base_dmg = s.view(rad).attack_damage;

    // Measure baseline Shadowraze damage against Dire hero.
    let mark0 = s.checkpoint();
    s.hero(rad)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(secs(2.0));
    let base_spell_dmg = s.events_for(rad).since(mark0).damaged(dire).total();
    assert!(base_spell_dmg > 0, "baseline raze dealt damage");

    // Reset pools/cooldowns and take Amplify Damage rune.
    s.hero(rad).refresh_hero(true, true);
    s.hero(dire).refresh_hero(true, true);
    s.hero(dire).clear_modifiers(dire);
    s.spawn_rune(RuneKind::AmplifyDamage, spot);
    let rune_id = s
        .view_of(rad)
        .rune_of_kind(RuneKind::AmplifyDamage)
        .unwrap()
        .id;
    s.hero(rad).take(Target::Unit(rune_id));
    s.wait_for_effect(rad, EffectId::RUNE_AMPLIFY_DAMAGE, secs(1.0));

    let boosted_dmg = s.view(rad).attack_damage;
    let expected_dmg = base_dmg + base_dmg * 80 / 100;
    assert!(
        (boosted_dmg - expected_dmg).abs() <= 1,
        "adds 80% of base attack damage (within 1u Fixed rounding): got {boosted_dmg}, expected ~{expected_dmg} from base {base_dmg}"
    );

    let mark1 = s.checkpoint();
    s.hero(rad)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(secs(2.0));
    let amped_spell_dmg = s.events_for(rad).since(mark1).damaged(dire).total();
    // Base Raze 1 = 90 magic * 0.75 = 67.5 -> 68; with +15% spell amp: 90 * 1.15 * 0.75 = 77.6 -> 78.
    assert!(
        amped_spell_dmg > base_spell_dmg + (base_spell_dmg * 12 / 100),
        "15% spell amp increases spell damage: base={base_spell_dmg}, amped={amped_spell_dmg}"
    );

    s.wait_for_effect_end(rad, EffectId::RUNE_AMPLIFY_DAMAGE, secs(46.0));
    assert_eq!(s.view(rad).attack_damage, base_dmg);
}

#[test]
fn an_arcane_rune_cuts_cooldowns_a_quarter_and_mana_costs_thirty_percent() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.hero(rad).at(spot).level(1).learn(AbilityId::RAZE_NEAR, 1);
    let base_cost = s
        .view(rad)
        .ability(AbilityId::RAZE_NEAR)
        .mana_cost
        .expect("raze mana cost");
    assert_eq!(base_cost, 75, "shadowraze AbilityManaCost");

    s.spawn_rune(RuneKind::Arcane, spot);
    let rune_id = s.view_of(rad).rune_of_kind(RuneKind::Arcane).unwrap().id;
    s.hero(rad).take(Target::Unit(rune_id));
    s.wait_for_effect(rad, EffectId::RUNE_ARCANE, secs(1.0));

    let cut_cost = s
        .view(rad)
        .ability(AbilityId::RAZE_NEAR)
        .mana_cost
        .expect("cut mana cost");
    assert_eq!(cut_cost, 52, "70% of 75 mana rounded down to 52");

    // Shadowraze base cooldown is 9s (7.42); Arcane reduces it by 25% to 6.75s.
    s.hero(rad)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(secs(2.0));
    s.advance(secs(6.0));
    assert!(!s.view(rad).ability_ready(AbilityId::RAZE_NEAR));
    s.advance(secs(1.2));
    assert!(
        s.view(rad).ability_ready(AbilityId::RAZE_NEAR),
        "cooldown cut by 25% (9s -> 6.75s)"
    );

    s.wait_for_effect_end(rad, EffectId::RUNE_ARCANE, secs(45.0));
    assert_eq!(
        s.view(rad).ability(AbilityId::RAZE_NEAR).mana_cost,
        Some(base_cost)
    );
}

#[test]
fn a_regeneration_rune_mends_six_percent_a_second_damped_to_one_by_a_hero_and_ends_when_full() {
    let spot = spots()[RIVER_TOP];
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .with_spectator()
        .rule(|r| {
            r.runes = RuneSet::ALL;
            r.objectives = ObjectiveSet::NONE;
        })
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(spot),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.hero(rad).set_pools(25, 25);
    s.hero(dire).item("item_dagon");
    let max_hp = s.view(rad).max_hp;
    let max_mana = s.view(rad).max_mana;

    s.spawn_rune(RuneKind::Regeneration, spot);
    let rune_id = s
        .view_of(rad)
        .rune_of_kind(RuneKind::Regeneration)
        .unwrap()
        .id;
    s.hero(rad).take(Target::Unit(rune_id));
    s.wait_for_effect(rad, EffectId::RUNE_REGENERATION, secs(1.0));
    assert_eq!(
        s.view(rad).effect_stacks(EffectId::RUNE_REGENERATION),
        Some(6)
    );

    let (hp0, mana0) = (s.view(rad).hp, s.view(rad).mana);
    s.advance(secs(1.0));
    let (gained_hp, gained_mana) = (s.view(rad).hp - hp0, s.view(rad).mana - mana0);
    assert!(
        gained_hp >= max_hp * 5 / 100,
        "at least ~6% max HP/s: gained={gained_hp}, max={max_hp}"
    );
    assert!(
        gained_mana >= max_mana * 5 / 100,
        "at least ~6% max mana/s: gained={gained_mana}, max={max_mana}"
    );

    // A hero spell damps Regeneration to 1%/s for 3 seconds.
    s.hero(rad).set_pools(70, 25);
    s.hero(dire).at(spot + Vec2::from_ints(250, 0));
    s.hero(dire)
        .use_item_on("item_dagon", rad)
        .until_damage_on_within(rad, secs(2.0));
    s.hero(dire).at(spots()[DIRE_JUNGLE]);
    assert_eq!(
        s.view(rad).effect_stacks(EffectId::RUNE_REGENERATION),
        Some(1)
    );
    let (hp1, mana1) = (s.view(rad).hp, s.view(rad).mana);
    s.advance(secs(1.0));
    let damped_hp = s.view(rad).hp - hp1;
    let damped_mana = s.view(rad).mana - mana1;
    assert!(
        damped_hp <= max_hp / 100 + 8,
        "damped to ~1% HP/s: gained={damped_hp}, max={max_hp}"
    );
    assert!(
        damped_mana <= max_mana / 100 + 8,
        "damped to ~1% mana/s: gained={damped_mana}, max={max_mana}"
    );

    // After the 3s damping window ends, regeneration returns to 6%/s.
    s.advance(secs(2.5));
    assert_eq!(
        s.view(rad).effect_stacks(EffectId::RUNE_REGENERATION),
        Some(6)
    );
    s.hero(rad).set_pools(25, 25);
    let hp2 = s.view(rad).hp;
    s.advance(secs(1.0));
    assert!(
        s.view(rad).hp - hp2 >= max_hp * 5 / 100,
        "back to ~6%/s after 3s: gained={}",
        s.view(rad).hp - hp2
    );

    // Filling both pools ends the Regeneration rune.
    s.hero(rad).refresh_hero(false, true);
    s.wait_for_effect_end(rad, EffectId::RUNE_REGENERATION, secs(1.0));
}

#[test]
fn a_creep_or_a_tower_does_not_damp_a_regeneration_rune() {
    let spot = spots()[RIVER_TOP];
    let (mut s, [rad, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .with_spectator()
        .rule(|r| {
            r.runes = RuneSet::ALL;
            r.objectives = ObjectiveSet::NONE;
        })
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(spot),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.hero(rad).set_pools(25, 25);
    let max_hp = s.view(rad).max_hp;
    s.spawn_rune(RuneKind::Regeneration, spot);
    let rune_id = s
        .view_of(rad)
        .rune_of_kind(RuneKind::Regeneration)
        .unwrap()
        .id;
    s.hero(rad).take(Target::Unit(rune_id));
    s.wait_for_effect(rad, EffectId::RUNE_REGENERATION, secs(1.0));

    // Spawn an enemy lane creep next to Radiant and let it land an attack.
    s.create_creeps(rad, true, spot + Vec2::from_ints(120, 0));
    let mark = s.checkpoint();
    s.wait_until(secs(4.0), "enemy creep hits hero", |s| {
        s.events_for(rad).since(mark).damaged(rad).any()
    });
    assert_eq!(
        s.view(rad).effect_stacks(EffectId::RUNE_REGENERATION),
        Some(6),
        "damped by players only"
    );
    s.kill_creeps(bota_proto::CreepSide::Dire);
    s.hero(rad).set_pools(25, 25);
    let hp0 = s.view(rad).hp;
    s.advance(secs(1.0));
    assert!(
        s.view(rad).hp - hp0 >= max_hp * 5 / 100,
        "creep damage does not damp regeneration: gained={} of max={max_hp}",
        s.view(rad).hp - hp0
    );
}

#[test]
fn an_invisibility_rune_fades_the_hero_from_the_other_side_after_two_seconds_until_it_attacks() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Invisibility);
    let at = s.view(rad).pos;
    s.hero(dire).at(at + Vec2::from_ints(300, 0)).hold();
    s.advance(secs(1.0));
    assert!(
        s.entity_of(dire, rad).is_some(),
        "still visible while fading"
    );
    s.advance(secs(1.5));
    assert!(
        s.entity_of(dire, rad).is_none(),
        "gone from Dire's view after 2s fade"
    );
    assert!(
        s.view(rad).statuses.bits & StatusFlags::INVISIBLE != 0,
        "own side sees INVISIBLE status"
    );

    // Attacking a Dire creep breaks invisibility and reveals the hero.
    s.create_creeps(rad, true, at + Vec2::from_ints(150, 0));
    let creep = s
        .view_of(rad)
        .units()
        .find(|u| {
            u.team == Team::Dire && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
        })
        .expect("Dire creep")
        .id;
    s.hero(rad).attack(Target::Unit(creep));
    s.wait_for_effect_end(rad, EffectId::RUNE_INVISIBILITY, secs(4.0));
    s.advance(ms(100));
    assert!(
        s.entity_of(dire, rad).is_some(),
        "visible to Dire again once it struck"
    );
}

#[test]
fn an_invisibility_rune_disguise_defeats_true_sight_until_an_enemy_tower_approaches() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Invisibility);
    let at = s.view(rad).pos;
    s.hero(rad).stop();
    // Place Dire Sentry Ward + Dire Observer Ward at the spot, then move Dire hero far away
    // before fade completes so Disguise activates despite Sentry true sight.
    s.hero(dire)
        .at(at + Vec2::from_ints(120, 0))
        .item("item_ward_sentry");
    s.hero(dire)
        .use_item_on("item_ward_sentry", at + Vec2::from_ints(80, 0))
        .until_cast_within(secs(2.0));
    s.hero(dire).item("item_ward_observer");
    s.hero(dire)
        .use_item_on("item_ward_observer", at + Vec2::from_ints(100, 0))
        .until_cast_within(secs(2.0));
    s.hero(dire).at(spots()[DIRE_JUNGLE]);
    assert!(
        s.entity_of(dire, rad).is_some(),
        "ordinary ward vision sees hero during fade"
    );
    let speed = s.view(rad).move_speed;
    s.wait_for_effect(rad, EffectId::RUNE_DISGUISE, secs(3.0));
    let disguise = s
        .view(rad)
        .effect(EffectId::RUNE_DISGUISE)
        .expect("wearer sees RUNE_DISGUISE");
    assert!(disguise.ticks_left.is_some());
    assert_eq!(s.view(rad).move_speed, speed, "Disguise adds no speed");
    assert!(
        s.entity_of(dire, rad).is_none(),
        "Disguise hides hero even inside enemy Sentry Ward"
    );

    // Approach within 900u of a real Dire Tier 1 tower: tower breaks Disguise and reveals hero.
    let tower_pos = s
        .view_of(dire)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .expect("Dire tower")
        .pos;
    s.hero(rad).at(tower_pos + Vec2::from_ints(-700, 0));
    s.wait_for_effect_end(rad, EffectId::RUNE_DISGUISE, secs(1.0));
    assert!(
        s.view(rad).has_effect(EffectId::RUNE_INVISIBILITY),
        "base invisibility remains after Disguise breaks"
    );
    assert!(
        s.entity_of(dire, rad).is_some(),
        "tower breaks Disguise and reveals hero"
    );

    // Return to the Sentry Ward spot far from the tower: Disguise is NOT restored, so Sentry sees hero.
    s.hero(rad).at(at);
    s.advance(ms(200));
    assert!(!s.view(rad).has_effect(EffectId::RUNE_DISGUISE));
    assert!(
        s.entity_of(dire, rad).is_some(),
        "the same rune does not restore Disguise"
    );
}

#[test]
fn towers_and_fountains_prevent_disguise_at_fade_but_barracks_do_not() {
    // 1. Enemy Tower prevents Disguise at fade.
    {
        let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Invisibility);
        let tower_pos = s
            .view_of(dire)
            .units()
            .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
            .expect("Dire tower")
            .pos;
        s.hero(rad).at(tower_pos + Vec2::from_ints(-800, 0));
        s.advance(secs(2.5));
        assert!(
            !s.view(rad).has_effect(EffectId::RUNE_DISGUISE),
            "enemy tower within 1025u prevents Disguise at fade"
        );
    }

    // 2. Enemy Fountain prevents Disguise at fade.
    {
        let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Invisibility);
        let fountain_pos = s
            .view_of(dire)
            .units()
            .find(|u| u.team == Team::Dire && u.kind == UnitKind::Fountain)
            .expect("Dire fountain")
            .pos;
        // Move Dire hero far away so only the Fountain is near.
        s.hero(dire).at(spots()[RADIANT_JUNGLE]);
        s.hero(rad)
            .invulnerable(true)
            .at(fountain_pos + Vec2::from_ints(-850, 0));
        s.advance(secs(2.5));
        assert!(
            !s.view(rad).has_effect(EffectId::RUNE_DISGUISE),
            "enemy fountain within 1025u prevents Disguise at fade"
        );
    }

    // 3. Enemy Barracks alone (all nearby towers destroyed) does NOT prevent Disguise at fade.
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .all_vision(true)
            .immortal_structures(false)
            .rule(|r| {
                r.runes = RuneSet::ALL;
                r.objectives = ObjectiveSet::NONE;
            })
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(spots()[RADIANT_JUNGLE]),
            ])
            .build();
        let barracks_pos = s
            .view_of(rad)
            .units()
            .find(|u| u.team == Team::Dire && u.kind == UnitKind::Barracks)
            .expect("Dire barracks")
            .pos;
        // Destroy all Dire towers within 1500u of that barracks so only barracks stands nearby.
        let nearby_towers: Vec<EntityId> = s
            .view_of(rad)
            .units()
            .filter(|u| {
                u.team == Team::Dire
                    && u.kind == UnitKind::Tower
                    && u.pos.within(barracks_pos, rules::units(1500))
            })
            .map(|u| u.id)
            .collect();
        for t in nearby_towers {
            s.hero(rad).destroy(Target::Unit(t));
        }
        let spot = spots()[RIVER_TOP];
        s.hero(rad).at(spot);
        s.spawn_rune(RuneKind::Invisibility, spot);
        let rune_id = s
            .view_of(rad)
            .rune_of_kind(RuneKind::Invisibility)
            .unwrap()
            .id;
        s.hero(rad).take(Target::Unit(rune_id));
        s.wait_for_effect(rad, EffectId::RUNE_INVISIBILITY, secs(1.0));
        // Stand 500u in front of the barracks (away from fountain).
        s.hero(rad).at(barracks_pos + Vec2::from_ints(-500, -500));
        s.advance(secs(2.5));
        assert!(
            s.view(rad).has_effect(EffectId::RUNE_DISGUISE),
            "enemy barracks does not prevent Disguise at fade"
        );
        let _ = dire;
    }
}

#[test]
fn disguise_ends_at_the_first_runes_expiry_even_if_a_second_rune_is_active() {
    for take_second in [false, true] {
        let (mut s, [rad, _]) = setup_and_take_rune(RuneKind::Invisibility);
        let spot = spots()[RIVER_TOP];
        s.wait_for_effect(rad, EffectId::RUNE_DISGUISE, secs(3.0));
        let first_started = s.game_time() - secs(2.0);
        if take_second {
            s.advance(secs(5.0));
            s.spawn_rune(RuneKind::Invisibility, spot);
            let rune_id = s
                .view_of(rad)
                .rune_of_kind(RuneKind::Invisibility)
                .unwrap()
                .id;
            s.hero(rad).take(Target::Unit(rune_id));
            s.wait_until(secs(1.0), "second invis rune taken", |s| {
                s.full_view().as_view().runes.is_empty()
            });
        }
        // Advance to ~44.0s from first pickup: Disguise is still active.
        let elapsed = s.game_time() - first_started;
        let to_44s = secs(44.0).saturating_sub(elapsed);
        if !to_44s.is_zero() {
            s.advance(to_44s);
        }
        assert!(
            s.view(rad).has_effect(EffectId::RUNE_DISGUISE),
            "take_second={take_second}: Disguise active just before 45s"
        );
        // Cross 45s from first pickup: Disguise ends even if a 2nd Invis rune extended base invis.
        s.advance(secs(2.0));
        assert!(
            !s.view(rad).has_effect(EffectId::RUNE_DISGUISE),
            "take_second={take_second}: Disguise ends at first rune's 45s expiry"
        );
        assert_eq!(
            s.view(rad).has_effect(EffectId::RUNE_INVISIBILITY),
            take_second
        );
    }
}

#[test]
fn an_attack_removes_disguise_even_after_casting_away_the_base_invisibility() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Invisibility);
    let at = s.view(rad).pos;
    s.hero(rad)
        .stop()
        .level(7)
        .learn(AbilityId::RAZE_NEAR, 1)
        .refresh_hero(true, true);
    s.hero(dire)
        .at(at + Vec2::from_ints(120, 0))
        .item("item_ward_sentry");
    s.hero(dire)
        .use_item_on("item_ward_sentry", at + Vec2::from_ints(80, 0))
        .until_cast_within(secs(2.0));
    s.hero(dire).item("item_ward_observer");
    s.hero(dire)
        .use_item_on("item_ward_observer", at + Vec2::from_ints(100, 0))
        .until_cast_within(secs(2.0));
    s.hero(dire).at(spots()[DIRE_JUNGLE]);
    s.wait_for_effect(rad, EffectId::RUNE_DISGUISE, secs(3.0));

    // Casting Shadowraze breaks base Invisibility, but Disguise keeps hero hidden from Sentry.
    s.hero(rad)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(secs(2.0));
    s.advance(ms(200));
    assert!(!s.view(rad).has_effect(EffectId::RUNE_INVISIBILITY));
    assert!(s.view(rad).has_effect(EffectId::RUNE_DISGUISE));
    assert!(s.entity_of(dire, rad).is_none());

    // Attacking a Dire creep breaks Disguise and reveals hero to Sentry/Observer.
    s.create_creeps(rad, true, at + Vec2::from_ints(150, 0));
    let creep = s
        .view_of(rad)
        .units()
        .find(|u| {
            u.team == Team::Dire && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
        })
        .expect("Dire creep")
        .id;
    s.hero(rad).attack(Target::Unit(creep));
    s.wait_for_effect_end(rad, EffectId::RUNE_DISGUISE, secs(4.0));
    s.advance(ms(100));
    assert!(s.entity_of(dire, rad).is_some());
}

#[test]
fn an_enemy_hero_at_fade_prevents_disguise_for_the_life_of_the_rune() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Invisibility);
    let at = s.view(rad).pos;
    s.hero(rad).stop();
    s.hero(dire)
        .at(at + Vec2::from_ints(300, 0))
        .hold()
        .item("item_ward_sentry");
    s.hero(dire)
        .use_item_on("item_ward_sentry", at + Vec2::from_ints(80, 0))
        .until_cast_within(secs(2.0));
    s.hero(dire).item("item_ward_observer");
    s.hero(dire)
        .use_item_on("item_ward_observer", at + Vec2::from_ints(100, 0))
        .until_cast_within(secs(2.0));
    s.advance(secs(2.5));
    assert!(
        !s.view(rad).has_effect(EffectId::RUNE_DISGUISE),
        "enemy hero nearby during fade prevents Disguise"
    );
    assert!(
        s.entity_of(dire, rad).is_some(),
        "Sentry reveals ordinary invisibility"
    );

    s.hero(dire).at(at + Vec2::from_ints(1550, 0));
    s.advance(ms(300));
    assert!(
        !s.view(rad).has_effect(EffectId::RUNE_DISGUISE),
        "departed enemy hero does not trigger another grant check"
    );
    assert!(s.entity_of(dire, rad).is_some());
}

#[test]
fn a_cast_breaks_an_invisibility_rune() {
    let (mut s, [rad, _]) = setup_and_take_rune(RuneKind::Invisibility);
    s.hero(rad)
        .level(7)
        .learn(AbilityId::RAZE_NEAR, 1)
        .refresh_hero(true, true);
    s.advance(secs(3.0));
    assert!(s.view(rad).has_effect(EffectId::RUNE_INVISIBILITY));
    s.hero(rad)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(secs(2.0));
    s.wait_for_effect_end(rad, EffectId::RUNE_INVISIBILITY, secs(1.0));
}

#[test]
fn a_shield_rune_takes_half_the_maximum_health_of_every_kind_of_damage_before_health() {
    let (mut s, [rad, _]) = setup_and_take_rune(RuneKind::Shield);
    let max_hp = s.view(rad).max_hp;
    let barrier = max_hp * 50 / 100;
    let before = s.view(rad).hp;
    let half = (barrier / 2) as u16;
    s.hero(rad).damage(half, DamageKind::Pure);
    assert_eq!(s.view(rad).hp, before, "the barrier absorbed Pure damage");
    let left = s
        .view(rad)
        .effect_stacks(EffectId::RUNE_SHIELD)
        .expect("RUNE_SHIELD stacks advertise remaining barrier");
    assert_eq!(left as i32, barrier - i32::from(half));

    s.hero(rad).damage(barrier as u16, DamageKind::Physical);
    assert!(
        s.view(rad).hp < before,
        "overflow beyond remaining barrier damaged health"
    );
    assert!(
        !s.view(rad).has_effect(EffectId::RUNE_SHIELD),
        "and the barrier is gone"
    );
}

#[test]
fn a_shield_rune_runs_out_after_seventy_five_seconds() {
    let (mut s, [rad, _]) = setup_and_take_rune(RuneKind::Shield);
    s.advance(secs(74.0));
    assert!(s.view(rad).has_effect(EffectId::RUNE_SHIELD));
    s.wait_for_effect_end(rad, EffectId::RUNE_SHIELD, secs(2.0));
}

#[test]
fn an_illusion_rune_makes_two_illusions_that_deal_35_percent_and_take_300_percent() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Illusion);
    let hero_pos = s.view(rad).pos;
    let made: Vec<EntityId> = s
        .view(rad)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .map(|u| u.id)
        .collect();
    assert_eq!(made.len(), 2, "two illusions");
    for &ill in &made {
        let u = s.view_of(rad).unit(ill).expect("illusion view");
        assert_eq!(u.team, Team::Radiant);
        assert!(u.is_illusion);
        assert_ne!(u.pos, hero_pos, "beside the hero, not in it");
    }

    // 300% damage taken: 100 Pure damage deals 300 HP damage.
    let hp_before = s.view_of(rad).unit(made[0]).unwrap().hp;
    s.hero(rad)
        .damage_on(Target::Unit(made[0]), 100, DamageKind::Pure);
    let hp_after = s.view_of(rad).unit(made[0]).unwrap().hp;
    assert_eq!(hp_before - hp_after, 300, "illusion takes 300% damage");

    // 35% physical outgoing damage: compare illusion attack vs real hero attack on a Dire dummy.
    let ill_pos = s.view_of(rad).unit(made[1]).unwrap().pos;
    s.hero(dire)
        .at(ill_pos + Vec2::from_ints(150, 0))
        .hold()
        .refresh_hero(true, true);
    let dire_for_rad = s.entity_of(rad, dire).expect("Dire visible");
    let ill_handle = s.unit_handle(rad, made[1]);
    let mark_ill = s.checkpoint();
    s.unit(ill_handle).attack(Target::Unit(dire_for_rad));
    s.wait_until(secs(3.0), "illusion lands an attack", |s| {
        s.events_for(rad).since(mark_ill).damaged(dire).any()
    });
    let ill_hit = *s
        .events_for(rad)
        .since(mark_ill)
        .damaged(dire)
        .amounts()
        .first()
        .expect("illusion hit damage");
    s.unit(ill_handle).stop();

    s.hero(dire).refresh_hero(true, true);
    let mark_hero = s.checkpoint();
    s.hero(rad).attack(Target::Unit(dire_for_rad));
    s.wait_until(secs(3.0), "real hero lands an attack", |s| {
        s.events_for(rad).since(mark_hero).damaged(dire).any()
    });
    let hero_hit = *s
        .events_for(rad)
        .since(mark_hero)
        .damaged(dire)
        .amounts()
        .first()
        .expect("hero hit damage");
    s.hero(rad).stop();
    let ratio_pct = ill_hit * 100 / hero_hit.max(1);
    assert!(
        (25..=45).contains(&ratio_pct),
        "illusion deals ~35% outgoing damage: ill_hit={ill_hit}, hero_hit={hero_hit} ({ratio_pct}%)"
    );

    // An illusion casts nothing.
    s.hero(rad).level(1).learn(AbilityId::RAZE_NEAR, 1);
    s.unit(ill_handle)
        .try_order(Order::Cast {
            slot: bota_proto::AbilitySlot(0),
            target: Target::None,
        })
        .expect_rejected(RejectReason::NotCastable);

    // The other side cannot tell which body is the hero from the scoreboard.
    assert!(
        s.view_of(dire).as_view().players[0].unit.is_none(),
        "which body is the hero is kept from enemy scoreboard"
    );

    // Move Dire away so it does not auto-attack Radiant while waiting for illusion expiry.
    s.hero(dire).at(spots()[DIRE_JUNGLE]);

    // Illusions expire after 75 seconds.
    s.wait_until(secs(76.0), "illusions expire after 75s", |s| {
        s.view(rad)
            .allied_illusions_of(HeroId::SHADOW_FIEND)
            .count()
            == 0
    });
}

#[test]
fn a_second_illusion_rune_replaces_the_first_pair() {
    let (mut s, [rad, _]) = setup_and_take_rune(RuneKind::Illusion);
    let first_pair: BTreeSet<EntityId> = s
        .view(rad)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .map(|u| u.id)
        .collect();
    assert_eq!(first_pair.len(), 2, "first rune spawns two illusions");

    // Actually take a second Illusion Rune (fixing the legacy test which forgot to take it).
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Illusion, spot);
    let rune_id = s
        .view_of(rad)
        .rune_of_kind(RuneKind::Illusion)
        .expect("second illusion rune")
        .id;
    s.hero(rad).take(Target::Unit(rune_id));
    s.wait_until(secs(1.0), "second illusion rune taken", |s| {
        s.full_view().as_view().runes.is_empty()
    });

    let second_pair: BTreeSet<EntityId> = s
        .view(rad)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .map(|u| u.id)
        .collect();
    assert_eq!(second_pair.len(), 2, "two again, not four");
    assert!(
        first_pair.is_disjoint(&second_pair),
        "first pair was replaced by a fresh pair: first={first_pair:?}, second={second_pair:?}"
    );
}

#[test]
fn a_rune_does_not_spawn_when_the_match_does_not_ask_for_its_kind() {
    let (mut s, _) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .rule(|r| {
            r.objectives = ObjectiveSet::NONE;
            r.runes = RuneSet::of(RuneKind::Water);
        })
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert!(cross_minute(&mut s, 0).is_empty());
    assert_eq!(cross_minute(&mut s, 2).len(), 2);
    assert!(cross_minute(&mut s, 6).is_empty());
}

#[test]
fn a_cheat_puts_a_rune_at_the_spot_nearest_the_cursor_as_the_schedule_does() {
    let jungle = spots()[RADIANT_JUNGLE];
    let near = Vec2::from_ints(jungle.x.to_int() + 900, jungle.y.to_int() - 300);
    let cheat_order = |kind| Order::Cheat {
        cheat: Cheat::SpawnRune { kind, at: near },
    };

    let (mut s, [rad, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .rule(|r| {
            r.objectives = ObjectiveSet::NONE;
            r.runes = RuneSet::of(RuneKind::Haste).with(RuneKind::Bounty);
        })
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    let prev = s.spectator().recent_events().len();
    s.hero(rad)
        .try_order(cheat_order(RuneKind::Haste))
        .expect_accepted();
    let spawned: Vec<(RuneKind, Vec2)> = s
        .spectator()
        .recent_events()
        .iter()
        .skip(prev)
        .filter_map(|e| match e.kind {
            EventKind::RuneSpawned { kind, at } => Some((kind, at)),
            _ => None,
        })
        .collect();
    assert_eq!(
        spawned,
        vec![(RuneKind::Haste, jungle)],
        "placed at the spot nearest the cursor"
    );
    assert_eq!(s.full_view().as_view().runes.len(), 1);

    s.hero(rad)
        .try_order(cheat_order(RuneKind::Bounty))
        .expect_accepted();
    let worth: Vec<Option<i32>> = s
        .full_view()
        .as_view()
        .runes
        .iter()
        .filter(|r| r.kind == RuneKind::Bounty)
        .map(|r| r.gold)
        .collect();
    assert_eq!(worth, vec![Some(40)], "gold fixed by the clock");

    // A kind outside the match's RuneSet is refused.
    s.hero(rad)
        .try_order(cheat_order(RuneKind::Shield))
        .expect_rejected(RejectReason::BadCheat);

    // Without cheats enabled, SpawnRune is refused with NoCheats.
    let (mut plain, [rad2, _]) = TestServer::builder()
        .map(DOTA_ID)
        .cheats(false)
        .rule(|r| {
            r.objectives = ObjectiveSet::NONE;
            r.runes = RuneSet::of(RuneKind::Haste).with(RuneKind::Bounty);
        })
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    plain
        .hero(rad2)
        .try_order(cheat_order(RuneKind::Haste))
        .expect_rejected(RejectReason::NoCheats);
}

#[test]
fn a_cheat_rune_is_refused_on_a_map_without_rune_spots() {
    let (mut s, [rad, _]) = TestServer::builder()
        .map(bota_proto::MapId(1))
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.hero(rad)
        .try_order(Order::Cheat {
            cheat: Cheat::SpawnRune {
                kind: RuneKind::Haste,
                at: Vec2::from_ints(9000, 9000),
            },
        })
        .expect_rejected(RejectReason::BadCheat);
}

#[test]
fn a_seat_that_names_a_rune_as_its_view_does_takes_it() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Haste, spot);
    s.hero(rad)
        .at(Vec2::from_ints(spot.x.to_int() - 500, spot.y.to_int()));
    s.advance(ms(100));

    let seat_name = s.view_of(rad).rune_of_kind(RuneKind::Haste).unwrap().id;
    let spec_name = s.full_view().rune_of_kind(RuneKind::Haste).unwrap().id;
    assert_ne!(
        seat_name, spec_name,
        "seat's wire handle is per-seat, not the spectator's handle"
    );

    let start = s.game_time();
    s.hero(rad).take(Target::Unit(seat_name));
    s.wait_for_effect(rad, EffectId::RUNE_HASTE, secs(5.0));
    assert!(s.game_time() - start > ms(700), "hero walked to it");
}

#[test]
fn a_seat_that_walks_over_a_rune_does_not_take_it() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Haste, spot);
    s.hero(rad)
        .at(Vec2::from_ints(spot.x.to_int() - 500, spot.y.to_int()));
    s.advance(ms(100));
    let across = Vec2::from_ints(spot.x.to_int() + 500, spot.y.to_int());
    s.hero(rad).move_to(across).until_arrived_within(secs(6.0));
    assert_eq!(
        s.full_view().as_view().runes.len(),
        1,
        "walking over it leaves it lying"
    );
    assert!(!s.view(rad).has_effect(EffectId::RUNE_HASTE));
}

#[test]
fn a_seat_that_names_a_rune_as_its_view_does_destroys_it_by_an_attack_order() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Haste, spot);
    s.hero(rad)
        .at(Vec2::from_ints(spot.x.to_int() - 500, spot.y.to_int()));
    s.advance(ms(100));
    let seat_name = s.view_of(rad).rune_of_kind(RuneKind::Haste).unwrap().id;
    s.hero(rad).attack(Target::Unit(seat_name));
    s.wait_until(secs(5.0), "attack destroys rune", |s| {
        s.full_view().as_view().runes.is_empty()
    });
    assert!(!s.view(rad).has_effect(EffectId::RUNE_HASTE));
}

#[test]
fn unpicked_bounty_runes_stack_on_the_ring_ninety_units_round_the_first() {
    let (mut s, _) = rune_duel();
    for minute in [0, 4, 8, 12] {
        cross_minute(&mut s, minute);
    }
    for spot in [DIRE_JUNGLE, RADIANT_JUNGLE] {
        let origin = spots()[spot];
        let mut stacked = runes_near(&s, origin);
        stacked.sort_by_key(|r| r.gold);
        let golds: Vec<_> = stacked.iter().map(|r| r.gold).collect();
        assert_eq!(
            golds,
            [Some(40), Some(46), Some(52), Some(58)],
            "spot {spot}: opening, 4-, 8-, and 12-minute bounties persist"
        );
        let positions: Vec<Vec2> = stacked.iter().map(|r| r.pos).collect();
        assert_eq!(positions[0], origin, "first lies on the spawner");
        for later in &positions[1..] {
            assert!(
                about(origin, *later, 90),
                "spot {spot}: later bounty lies ~90u from origin: {later:?} of {origin:?}"
            );
        }
        assert!(spaced(&positions), "spot {spot}: {positions:?}");
    }
}

#[test]
fn at_every_spawner_of_the_map_a_second_rune_lies_ninety_units_from_the_first() {
    for (idx, origin) in spots().into_iter().enumerate() {
        let (mut s, _) = rune_duel();
        s.spawn_rune(RuneKind::Bounty, origin);
        s.spawn_rune(RuneKind::Bounty, origin);
        let stacked = runes_near(&s, origin);
        assert_eq!(stacked.len(), 2, "spawner {idx}");
        let on_origin = stacked.iter().filter(|r| r.pos == origin).count();
        let on_ring = stacked.iter().filter(|r| about(origin, r.pos, 90)).count();
        assert_eq!(on_origin, 1, "spawner {idx}: one on origin");
        assert_eq!(on_ring, 1, "spawner {idx}: second ~90u from origin");
    }
}

#[test]
fn a_third_and_a_fourth_stack_keep_the_ring_and_the_spacing() {
    let (mut s, _) = rune_duel();
    let origin = spots()[RADIANT_JUNGLE];
    for _ in 0..4 {
        s.spawn_rune(RuneKind::Bounty, origin);
    }
    let positions: Vec<Vec2> = runes_near(&s, origin).iter().map(|r| r.pos).collect();
    assert_eq!(positions.len(), 4);
    assert_eq!(positions.iter().filter(|&&p| p == origin).count(), 1);
    assert_eq!(
        positions.iter().filter(|&&p| about(origin, p, 90)).count(),
        3
    );
    assert!(spaced(&positions), "{positions:?}");
}

#[test]
fn the_ring_is_turned_by_a_draw_that_the_match_repeats_and_that_differs_between_moments() {
    let second_pos = |wait_ms: u64| {
        let (mut s, _) = rune_duel();
        let origin = spots()[RADIANT_JUNGLE];
        s.spawn_rune(RuneKind::Bounty, origin);
        s.advance(ms(wait_ms));
        s.spawn_rune(RuneKind::Bounty, origin);
        runes_near(&s, origin)
            .into_iter()
            .find(|r| r.pos != origin)
            .expect("second rune on ring")
            .pos
    };
    assert_eq!(
        second_pos(200),
        second_pos(200),
        "same match, same moment, same place"
    );
    let places: BTreeSet<Vec2> = (1..=12).map(|k| second_pos(k * 100)).collect();
    assert!(
        places.len() >= 6,
        "direction varies with the moment: {places:?}"
    );
}

#[test]
fn a_rune_taken_from_the_spawner_frees_it_for_the_next_spawn() {
    let (mut s, [rad, _]) = rune_duel();
    let origin = spots()[RADIANT_JUNGLE];
    s.spawn_rune(RuneKind::Bounty, origin);
    s.spawn_rune(RuneKind::Bounty, origin);
    s.hero(rad).at(origin);
    s.advance(ms(50));
    let on_origin = s
        .view_of(rad)
        .as_view()
        .runes
        .iter()
        .find(|r| r.pos == origin)
        .expect("first bounty on origin")
        .id;
    s.hero(rad).take(Target::Unit(on_origin));
    s.wait_until(secs(1.0), "first bounty taken", |s| {
        runes_near(s, origin).len() == 1
    });

    s.spawn_rune(RuneKind::Bounty, origin);
    let positions: Vec<Vec2> = runes_near(&s, origin).iter().map(|r| r.pos).collect();
    assert_eq!(positions.len(), 2);
    assert!(
        positions.contains(&origin),
        "new rune lands on origin again: {positions:?}"
    );
}

#[test]
fn a_stunned_hero_in_reach_takes_the_rune_only_when_the_stun_lifts() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Haste, spot);
    s.hero(rad).at(spot);
    s.advance(ms(50));
    let rune_id = s.view_of(rad).rune_of_kind(RuneKind::Haste).unwrap().id;
    s.hero(rad).stun(rad, secs(1.5));
    s.hero(rad).take(Target::Unit(rune_id));
    s.advance(secs(1.0));
    assert_eq!(
        s.full_view().as_view().runes.len(),
        1,
        "stunned hero does not take it while stunned"
    );
    s.wait_until(secs(1.5), "order executes once stun lifts", |s| {
        s.full_view().as_view().runes.is_empty()
    });
    assert!(s.view(rad).has_effect(EffectId::RUNE_HASTE));
}

#[test]
fn spawners_placing_runes_on_one_tick_draw_different_phases() {
    let (mut s, _) = rune_duel();
    cross_minute(&mut s, 0);
    cross_minute(&mut s, 4);
    let offset_at = |spot: usize| {
        let origin = spots()[spot];
        let second = runes_near(&s, origin)
            .into_iter()
            .find(|r| r.pos != origin)
            .expect("second bounty on ring")
            .pos;
        second - origin
    };
    assert_ne!(
        offset_at(DIRE_JUNGLE),
        offset_at(RADIANT_JUNGLE),
        "spawners placing runes on the same tick draw different phases"
    );
}

#[test]
fn illusion_rune_replaces_its_family_and_snapshots_the_heros_current_pools() {
    let (mut s, [rad, _]) = setup_and_take_rune(RuneKind::Illusion);
    let old_runes: BTreeSet<EntityId> = s
        .view(rad)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .map(|u| u.id)
        .collect();
    assert_eq!(old_runes.len(), 2);

    // Create independent Manta Style illusions alongside the Illusion Rune pair.
    s.hero(rad).item("item_manta");
    s.hero(rad)
        .use_item("item_manta")
        .until_cast_within(secs(2.0));
    s.wait_until(secs(1.0), "manta illusions appear", |s| {
        s.view(rad)
            .allied_illusions_of(HeroId::SHADOW_FIEND)
            .count()
            == 4
    });
    let manta_pair: BTreeSet<EntityId> = s
        .view(rad)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .map(|u| u.id)
        .filter(|id| !old_runes.contains(id))
        .collect();
    assert_eq!(manta_pair.len(), 2, "two independent Manta illusions");

    // Lower hero's current HP & mana before taking a 2nd Illusion Rune.
    let spot = spots()[RIVER_TOP];
    s.hero(rad).at(spot).set_pools(30, 40);
    let expected_hp = s.view(rad).hp;
    let expected_mana = s.view(rad).mana;

    s.spawn_rune(RuneKind::Illusion, spot);
    let rune_id = s.view_of(rad).rune_of_kind(RuneKind::Illusion).unwrap().id;
    s.hero(rad).take(Target::Unit(rune_id));
    s.wait_until(secs(1.0), "second illusion rune taken", |s| {
        s.full_view().as_view().runes.is_empty()
    });

    let current: BTreeSet<EntityId> = s
        .view(rad)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .map(|u| u.id)
        .collect();
    for &m in &manta_pair {
        assert!(current.contains(&m), "independent Manta illusion survives");
    }
    for &old in &old_runes {
        assert!(!current.contains(&old), "old Illusion Rune pair replaced");
    }
    let created: Vec<EntityId> = current
        .iter()
        .copied()
        .filter(|id| !manta_pair.contains(id))
        .collect();
    assert_eq!(created.len(), 2, "two fresh Illusion Rune illusions");
    for ill in created {
        let u = s.view_of(rad).unit(ill).unwrap();
        assert!(
            (u.hp - expected_hp).abs() <= 5,
            "illusion snapshots hero HP: got {}, expected ~{expected_hp}",
            u.hp
        );
        assert!(
            (u.mana - expected_mana).abs() <= 5,
            "illusion snapshots hero mana: got {}, expected ~{expected_mana}",
            u.mana
        );
    }
}

#[test]
fn amplify_damage_rune_amplifies_physical_quill_spray() {
    use bota_core::{DOTA_ID, map_of};
    use bota_proto::{
        AbilityId, EffectId, EventKind, Fixed, HeroId, ItemId, Order, RuneKind, Target, Team,
        UnitKind, Vec2,
    };
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};
    // COMB-21: Amplify Damage Rune (+15% Spell Amp) amplifies Bristleback physical Quill Spray.
    let (mut srv21, [bb, sven21]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BRISTLEBACK)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::QUILL_SPRAY, 4),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .item(ItemId::HEART),
        ])
        .build();
    srv21.start_game();
    let sven21_in_bb = srv21
        .find_unit(bb, |u| u.kind == UnitKind::Hero && u.team == Team::Dire)
        .unwrap();
    let sven21_id = srv21.unit_view(sven21_in_bb).id;
    srv21.clear_events();
    srv21.hero(bb).cast(AbilityId::QUILL_SPRAY);
    srv21.advance(ms(300));
    let base_quill = srv21
        .events_for(bb)
        .raw()
        .iter()
        .find_map(|e| match e.kind {
            EventKind::Damaged { target, amount, .. } if target == sven21_id => Some(amount),
            _ => None,
        })
        .unwrap();
    // Wait for Quill stacks to wear off, pick up Amplify Damage Rune, cast fresh Quill Spray.
    srv21.advance(secs(16.0));
    let rspot = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .find(|r| r.kind == bota_core::RuneSpotKind::River)
        .unwrap()
        .at;
    srv21.hero(bb).at(rspot + Vec2::from_ints(-80, 0));
    srv21.hero(sven21).at(rspot + Vec2::from_ints(120, 0));
    srv21.spawn_rune(RuneKind::AmplifyDamage, rspot);
    srv21.advance(ms(100));
    let rid = srv21
        .view_of(bb)
        .as_view()
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::AmplifyDamage && r.pos.within(rspot, Fixed::from_int(150)))
        .unwrap()
        .id;
    srv21.hero(bb).order(Order::Take {
        target: Target::Unit(rid),
    });
    srv21.wait_until(secs(3.0), "BB picks up Amplify Damage Rune", |s| {
        s.view(bb).has_effect(EffectId::RUNE_AMPLIFY_DAMAGE)
    });
    srv21.hero(bb).refresh();
    srv21.clear_events();
    srv21.hero(bb).cast(AbilityId::QUILL_SPRAY);
    srv21.advance(ms(300));
    let amp_quill = srv21
        .events_for(bb)
        .raw()
        .iter()
        .find_map(|e| match e.kind {
            EventKind::Damaged { target, amount, .. } if target == sven21_id => Some(amount),
            _ => None,
        })
        .unwrap();
    assert!(
        amp_quill > base_quill,
        "COMB-21: Amplify Damage Rune amplifies physical Quill Spray ({base_quill} -> {amp_quill})"
    );
}

#[test]
fn regeneration_rune_damped_by_enemy_summon_damage() {
    use bota_core::{DOTA_ID, map_of};
    use bota_proto::{
        AbilityId, DamageKind, Fixed, HeroId, Order, RuneKind, Target, Team, UnitKind, Vec2,
    };
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};
    // OBJ-17: Regeneration Rune is damped by enemy player-controlled summon (Lycan Wolf) damage.
    let (mut srv17, [axe17, lycan17]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).level(10),
            SeatSpec::dire(HeroId::LYCAN)
                .at(ARENA_EAST + Vec2::from_ints(400, 0))
                .level(7)
                .max_abilities(),
        ])
        .build();
    srv17.start_game();
    let rune_spot = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .find(|r| r.kind == bota_core::RuneSpotKind::River)
        .unwrap()
        .at;
    srv17.hero(axe17).at(rune_spot + Vec2::from_ints(-120, 0));
    srv17.hero(lycan17).at(rune_spot + Vec2::from_ints(350, 0));
    srv17.hero(lycan17).cast(AbilityId::SUMMON_WOLVES);
    srv17.wait_until(secs(1.5), "Dire Lycan Wolf spawns", |s| {
        s.find_unit(lycan17, |u| {
            u.kind == UnitKind::Summon && u.team == Team::Dire
        })
        .is_some()
    });
    let wolf17 = srv17
        .find_unit(lycan17, |u| {
            u.kind == UnitKind::Summon && u.team == Team::Dire
        })
        .unwrap();
    srv17.hero(lycan17).damage_on(axe17, 600, DamageKind::Pure);
    srv17.spawn_rune(RuneKind::Regeneration, rune_spot);
    srv17.advance(ms(100));
    let rune_id = srv17
        .view_of(axe17)
        .as_view()
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Regeneration && r.pos.within(rune_spot, Fixed::from_int(150)))
        .unwrap()
        .id;
    srv17.hero(axe17).order(Order::Take {
        target: Target::Unit(rune_id),
    });
    srv17.wait_until(secs(3.0), "Axe picks up Regeneration Rune", |s| {
        s.view(axe17).hp_regen > Fixed::from_int(40)
    });
    let regen_before = srv17.view(axe17).hp_regen;
    let axe_for_lycan = srv17
        .find_unit(lycan17, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant
        })
        .unwrap();
    srv17.unit(wolf17).attack(axe_for_lycan);
    srv17.wait_until(secs(3.0), "Wolf hit damps Regeneration Rune", |s| {
        s.view(axe17).hp_regen < regen_before / Fixed::from_int(2)
    });
}

/// S09-29: Activating an Illusion Rune disjoints incoming disjointable projectiles.
#[test]
fn illusion_rune_disjoints_incoming_projectiles() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::RuneKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_bottle"),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(550, 0))
                .learn(AbilityId::STORM_BOLT, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, sven], secs(15.0));

    s.hero(axe).demo_rune(RuneKind::Illusion);
    let rune_id = s
        .view_of(axe)
        .runes
        .first()
        .expect("Illusion Rune spawned")
        .id;
    s.hero(axe).take(rune_id);
    s.wait_until(secs(2.0), "Axe bottles Illusion Rune", |s| {
        s.view(axe)
            .items
            .iter()
            .flatten()
            .any(|it| it.rune.is_some())
    });
    s.hero(axe).at(ARENA_WEST).hold();
    s.hero(sven).at(ARENA_WEST + Vec2::from_ints(550, 0)).hold();

    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, axe)
        .until_cast();
    s.wait_until(secs(1.0), "Storm Hammer projectile in flight", |s| {
        s.view_of(axe)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::STORM_BOLT)))
    });

    let mark = s.checkpoint();
    s.hero(axe).use_item("item_bottle").until_cast();
    s.advance(secs(2.0));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::STORM_BOLT))
        .assert_none();
}
