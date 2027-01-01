//! Runes on the Dota 7.42a map: spawn schedules, fog/event privacy, pickup/attack orders,
//! per-rune effects, cheat spawning, stacked-Bounty ring geometry, and disjoint behavior.

use dotaoss_scenarios::Build as _;
use std::collections::{BTreeSet, HashSet};

use dotaoss_core::{DOTA_ID, POWER_ROTATION, RUNE_SPACING, map_of, rules};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, CreepSide, DamageKind, EffectId, EntityId, EventKind, Fixed,
    HeroId, Inflictor, ItemId, MapId, ModifierSpec, ObjectiveSet, Order, RejectReason, RulePreset,
    RuneKind, RuneSet, RuneView, StatusFlags, TakeTarget, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, SeatSpec, TestServer, UnitHandle,
};

use dotaoss_scenarios::helpers::pt;

const RIVER_TOP: usize = 0;
const RIVER_BOT: usize = 1;
const DIRE_JUNGLE: usize = 2;
const RADIANT_JUNGLE: usize = 3;

fn spots() -> [Vec2; 4] {
    let spots = map_of(DOTA_ID).rune_spots;
    std::array::from_fn(|at| spots[at].at)
}

fn seat_for(team: Team, hero: HeroId) -> SeatSpec {
    match team {
        Team::Radiant => Seat::rad(hero),
        Team::Dire => Seat::dire(hero),
        _ => unreachable!(),
    }
}

fn rune_world_opts<const N: usize>(
    preset: RulePreset,
    fog: bool,
    runes: RuneSet,
    seats: [SeatSpec; N],
) -> (TestServer, [SeatHandle; N]) {
    let mut b = TestServer::builder()
        .map(DOTA_ID)
        .preset(preset)
        .no_creeps()
        .with_spectator()
        .rule(move |r| {
            r.runes = runes;
            r.objectives = ObjectiveSet::NONE;
        });
    if fog {
        b = b.with_fog();
    }
    b.seats(seats).build()
}

fn rune_world<const N: usize>(seats: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    rune_world_opts(RulePreset::Default, true, RuneSet::ALL, seats)
}

fn rune_duel() -> (TestServer, [SeatHandle; 2]) {
    rune_world([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ])
}

fn full_runes(s: &TestServer) -> Vec<RuneView> {
    s.full_view().as_view().runes.clone()
}

fn wait_no_runes(s: &mut TestServer, limit: f64, msg: &str) {
    s.wait_until(limit.s(), msg, |s| s.full_view().as_view().runes.is_empty());
}

fn cross_minute(s: &mut TestServer, minute: u32) -> Vec<(RuneKind, Vec2)> {
    let before: BTreeSet<EntityId> = full_runes(s).into_iter().map(|r| r.id).collect();
    if minute == 0 {
        s.start_game();
    } else {
        s.set_game_time(minute * 60 - 1);
        s.wait_for_game_clock((minute * 60) as i32, 3.s());
    }
    full_runes(s)
        .into_iter()
        .filter(|r| !before.contains(&r.id))
        .map(|r| (r.kind, r.pos))
        .collect()
}

fn take_spawned_rune(s: &mut TestServer, seat: SeatHandle, kind: RuneKind, spot: Vec2) {
    s.spawn_rune(kind, spot);
    let rune_id = s.view_of(seat).rune_of_kind(kind).expect("rune visible").id;
    s.hero(seat).take(Target::Unit(rune_id));
    wait_no_runes(s, 2.0, "rune taken");
}

fn setup_and_take_rune(kind: RuneKind) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [rad, dire]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.hero(rad).at(spot);
    s.spawn_rune(kind, spot);
    let rune_id = s.view_of(rad).rune_of_kind(kind).expect("rune visible").id;
    let mark = s.checkpoint();
    s.hero(rad).take(Target::Unit(rune_id));
    s.wait_until(2.s(), "rune activated", |s| {
        s.events_for(rad).since(mark).all().any(|e| {
            matches!(e.kind, EventKind::RuneActivated { kind: got, bottled: false, .. } if got == kind)
        })
    });
    assert!(full_runes(&s).is_empty());
    (s, [rad, dire])
}

fn plant_sentry_and_obs(s: &mut TestServer, seat: SeatHandle, at: Vec2) {
    s.hero(seat)
        .item("item_ward_sentry")
        .use_item_on("item_ward_sentry", at + pt(80, 0))
        .until_cast_within(2.s());
    s.hero(seat)
        .item("item_ward_observer")
        .use_item_on("item_ward_observer", at + pt(100, 0))
        .until_cast_within(2.s());
}

fn dire_unit_pos(s: &TestServer, viewer: SeatHandle, kind: UnitKind) -> Vec2 {
    s.view_of(viewer)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == kind)
        .unwrap()
        .pos
}

fn about(origin: Vec2, at: Vec2, units: i32) -> bool {
    let d2 = origin.distance_squared(at);
    rules::units(units - 1).squared_raw() <= d2 && d2 <= rules::units(units + 1).squared_raw()
}

fn spaced(positions: &[Vec2]) -> bool {
    let least = rules::units(RUNE_SPACING).squared_raw();
    positions.iter().enumerate().all(|(i, a)| {
        positions[i + 1..]
            .iter()
            .all(|b| a.distance_squared(*b) >= least)
    })
}

fn runes_near(s: &TestServer, origin: Vec2) -> Vec<RuneView> {
    full_runes(s)
        .into_iter()
        .filter(|r| r.pos.within(origin, rules::units(250)))
        .collect()
}

fn sf_illusions(s: &TestServer, seat: SeatHandle) -> BTreeSet<EntityId> {
    s.view(seat)
        .allied_illusions_of(HeroId::SHADOW_FIEND)
        .map(|u| u.id)
        .collect()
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
    let (mut s, [viewer, other]) = rune_world([
        seat_for(team, HeroId::SHADOW_FIEND).at(at + pt(200, 0)),
        seat_for(other_team, HeroId::SHADOW_FIEND),
    ]);

    let spec_spawns = cross_minute(&mut s, minute);

    assert!(
        s.view_of(viewer)
            .as_view()
            .runes
            .iter()
            .any(|r| r.kind == kind && r.pos == at)
    );
    assert!(!s.view_of(other).as_view().runes.iter().any(|r| r.pos == at));
    assert!(spec_spawns.contains(&(kind, at)));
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
        let other = if side == Team::Radiant {
            Team::Dire
        } else {
            Team::Radiant
        };
        for (spot_seen, attacker_seen) in [(false, false), (true, true), (true, false)] {
            let (mut s, [attacker, watcher]) = rune_world([
                seat_for(side, HeroId::SHADOW_FIEND).at(at + pt(-400, 0)),
                seat_for(other, HeroId::SHADOW_FIEND),
            ]);
            if spot_seen {
                s.hero(watcher)
                    .at(at + pt(if attacker_seen { 400 } else { 600 }, 0));
            }
            if spot_seen && !attacker_seen {
                s.time_of_day(true);
            }
            s.spawn_rune(RuneKind::Haste, at);
            s.advance(100.ms());

            assert_eq!(!s.view_of(watcher).as_view().runes.is_empty(), spot_seen);
            assert_eq!(s.entity_of(watcher, attacker).is_some(), attacker_seen);

            let rune_id = s
                .view_of(attacker)
                .rune_of_kind(RuneKind::Haste)
                .unwrap()
                .id;
            let mark = s.checkpoint();
            let prev_spec = s.spectator().recent_events().len();
            s.hero(attacker).attack(Target::Unit(rune_id));
            wait_no_runes(&mut s, 3.0, "attack destroys rune");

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
                    .any(|e| denied(&e.kind))
            );
            assert_eq!(
                s.events_for(watcher)
                    .since(mark)
                    .all()
                    .any(|e| denied(&e.kind)),
                spot_seen && attacker_seen
            );
            assert!(
                s.spectator()
                    .recent_events()
                    .iter()
                    .skip(prev_spec)
                    .any(|e| denied(&e.kind))
            );
        }
    }
}

#[test]
fn the_horn_brings_a_bounty_rune_to_each_of_the_four_spots() {
    let (mut s, _) = rune_duel();
    s.advance(1.s());
    assert!(full_runes(&s).is_empty());

    let mut got = cross_minute(&mut s, 0);
    got.sort();
    let mut want: Vec<_> = spots()
        .into_iter()
        .map(|at| (RuneKind::Bounty, at))
        .collect();
    want.sort();
    assert_eq!(got, want);
    assert_eq!(
        full_runes(&s).iter().map(|r| r.gold).collect::<Vec<_>>(),
        [Some(40); 4]
    );
}

#[test]
fn water_comes_at_two_and_four_minutes_to_both_river_spots_and_goes_with_the_next_river_spawn() {
    let (mut s, _) = rune_duel();
    let river = [spots()[RIVER_TOP], spots()[RIVER_BOT]];
    for minute in [2, 4] {
        s.set_game_time(minute * 60 - 2);
        s.advance(500.ms());
        assert!(
            full_runes(&s)
                .iter()
                .all(|r| minute != 2 || r.kind != RuneKind::Water)
        );
        let water: Vec<Vec2> = cross_minute(&mut s, minute)
            .into_iter()
            .filter(|(k, _)| *k == RuneKind::Water)
            .map(|(_, at)| at)
            .collect();
        assert_eq!(water.len(), 2);
        assert!(river.iter().all(|at| water.contains(at)));
    }
    assert_eq!(
        full_runes(&s)
            .iter()
            .filter(|r| r.kind == RuneKind::Water)
            .count(),
        2
    );
    let spawns6 = cross_minute(&mut s, 6);
    assert!(full_runes(&s).iter().all(|r| r.kind != RuneKind::Water));
    assert!(spawns6.iter().all(|(k, _)| *k != RuneKind::Water));
}

#[test]
fn the_first_water_spawn_replaces_opening_river_bounties_and_keeps_jungle_bounties() {
    let (mut s, _) = rune_duel();
    cross_minute(&mut s, 0);
    let opening = full_runes(&s);
    assert_eq!(opening.len(), 4);

    s.set_game_time(118);
    s.advance(500.ms());
    assert_eq!(full_runes(&s), opening);

    cross_minute(&mut s, 2);
    let next = full_runes(&s);
    let river = [spots()[RIVER_TOP], spots()[RIVER_BOT]];
    for rune in opening {
        assert_eq!(
            next.iter().any(|r| r.id == rune.id),
            !river.contains(&rune.pos)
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
    cross_minute(&mut s, 2);
    let jungle = [spots()[DIRE_JUNGLE], spots()[RADIANT_JUNGLE]];
    for (minute, gold) in [(4, 46), (8, 52), (12, 58)] {
        let before: BTreeSet<EntityId> = full_runes(&s).iter().map(|r| r.id).collect();
        let got: Vec<Vec2> = cross_minute(&mut s, minute)
            .into_iter()
            .filter(|(k, _)| *k == RuneKind::Bounty)
            .map(|(_, at)| at)
            .collect();
        assert_eq!(got.len(), jungle.len());
        for origin in jungle {
            assert_eq!(
                got.iter()
                    .filter(|at| at.within(origin, rules::units(200)))
                    .count(),
                1
            );
        }
        let worth: Vec<i32> = full_runes(&s)
            .iter()
            .filter(|r| r.pos.within(jungle[0], rules::units(200)) && !before.contains(&r.id))
            .filter_map(|r| r.gold)
            .collect();
        assert_eq!(worth, [gold]);
    }
    assert_eq!(runes_near(&s, jungle[0]).len(), 4);
    assert_eq!(
        full_runes(&s)
            .iter()
            .filter(|r| r.pos == spots()[RIVER_TOP] && r.kind == RuneKind::Bounty)
            .count(),
        0
    );
}

#[test]
fn a_power_rune_comes_every_two_minutes_from_six_to_a_river_spot_and_never_repeats_in_a_cycle() {
    let (mut s, _) = rune_duel();
    let river = [spots()[RIVER_TOP], spots()[RIVER_BOT]];
    s.set_game_time(5 * 60 + 55);
    s.advance(2.s());
    assert!(full_runes(&s).iter().all(|r| !r.kind.is_power()));

    let mut kinds = Vec::new();
    for round in 0..21 {
        let power: Vec<_> = cross_minute(&mut s, 6 + 2 * round)
            .into_iter()
            .filter(|(k, _)| k.is_power())
            .collect();
        assert_eq!(power.len(), 1);
        assert!(river.contains(&power[0].1));
        assert_eq!(
            full_runes(&s).iter().filter(|r| r.kind.is_power()).count(),
            1
        );
        kinds.push(power[0].0);
    }
    let cycle_len = POWER_ROTATION.iter().count();
    for cycle in kinds.chunks(cycle_len) {
        let mut seen = RuneSet::NONE;
        for &kind in cycle {
            assert!(!seen.has(kind), "{kind:?} repeated: {kinds:?}");
            seen = seen.with(kind);
        }
        assert_eq!(seen.bits, POWER_ROTATION.bits);
    }
    assert_ne!(kinds[cycle_len - 1], kinds[cycle_len]);
}

#[test]
fn both_river_spots_get_power_runes_over_a_match() {
    let (mut s, _) = rune_duel();
    let mut at_spots = HashSet::new();
    for round in 0..14 {
        at_spots.extend(
            cross_minute(&mut s, 6 + 2 * round)
                .into_iter()
                .filter(|(k, _)| k.is_power())
                .map(|(_, at)| at),
        );
    }
    assert_eq!(at_spots.len(), 2);
}

#[test]
fn an_illusion_rune_spawns_from_the_river_alongside_every_other_power_kind() {
    let (mut s, _) = rune_duel();
    let mut power = Vec::new();
    for round in 0..28 {
        power.extend(
            cross_minute(&mut s, 6 + 2 * round)
                .into_iter()
                .map(|(k, _)| k)
                .filter(|k| k.is_power()),
        );
    }
    assert_eq!(power.len(), 28);
    for kind in [
        RuneKind::Haste,
        RuneKind::AmplifyDamage,
        RuneKind::Arcane,
        RuneKind::Regeneration,
        RuneKind::Invisibility,
        RuneKind::Shield,
        RuneKind::Illusion,
    ] {
        assert!(power.contains(&kind), "{kind:?}");
    }
}

#[test]
fn solo_mid_asked_for_runes_skips_the_first_events_and_plays_the_rest_of_the_schedule() {
    let (mut s, _) = rune_world_opts(
        RulePreset::SoloMid,
        false,
        RuneSet::ALL,
        [
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
    );
    assert!(cross_minute(&mut s, 0).is_empty() && cross_minute(&mut s, 2).is_empty());
    let four = cross_minute(&mut s, 4);
    assert_eq!(
        four.iter().filter(|(k, _)| *k == RuneKind::Water).count(),
        2
    );
    assert_eq!(
        four.iter().filter(|(k, _)| *k == RuneKind::Bounty).count(),
        2
    );
    assert_eq!(cross_minute(&mut s, 6).len(), 1);
    assert!(full_runes(&s).iter().all(|r| r.kind != RuneKind::Water));
    assert_eq!(cross_minute(&mut s, 8).len(), 3);

    let (mut plain, _) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .with_spectator()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert!(cross_minute(&mut plain, 4).is_empty() && cross_minute(&mut plain, 6).is_empty());
}

#[test]
fn the_full_map_plays_its_first_events_the_horns_bounties_and_the_water_of_two_minutes() {
    let (mut s, _) = rune_duel();
    assert_eq!(cross_minute(&mut s, 0).len(), 4);
    assert_eq!(
        cross_minute(&mut s, 2)
            .iter()
            .filter(|(k, _)| *k == RuneKind::Water)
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
    let ev = s.measure(rad, |s| s.advance(5.s()));
    assert!(
        !ev.all()
            .any(|e| matches!(e.kind, EventKind::RuneActivated { .. }))
    );
    assert_eq!(full_runes(&s).len(), 1);
    s.expect_no_effect(rad, EffectId::RUNE_HASTE);
}

#[test]
fn an_ordered_hero_takes_a_rune_from_within_150_units_and_a_courier_never_does() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Haste, spot);
    let courier = s.courier(rad).unwrap();
    s.unit(courier).at(spot);
    s.advance(200.ms());
    assert_eq!(full_runes(&s).len(), 1);

    let rune_id = s.view_of(rad).rune_of_kind(RuneKind::Haste).unwrap().id;
    s.unit(courier)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(rune_id),
        })
        .expect_rejected(RejectReason::WrongTargetKind);

    s.hero(rad)
        .at(spot + pt(140, 0))
        .take(Target::Unit(rune_id));
    wait_no_runes(&mut s, 1.0, "hero takes rune from 140u");
    s.expect_effect(rad, EffectId::RUNE_HASTE);
}

#[test]
fn an_order_to_take_a_rune_walks_the_hero_to_it() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Arcane, spot);
    s.hero(rad).at(spot + pt(-600, 0));
    s.advance(100.ms());
    let rune_id = s.view_of(rad).rune_of_kind(RuneKind::Arcane).unwrap().id;
    let start = s.game_time();
    s.hero(rad).take(Target::Unit(rune_id));
    wait_no_runes(&mut s, 6.0, "hero walks to Arcane rune");
    s.expect_effect(rad, EffectId::RUNE_ARCANE);
    assert!(s.game_time() - start > 700.ms());
}

#[test]
fn only_a_hero_may_be_ordered_to_take_a_rune() {
    let (mut s, [rad, dire]) = rune_duel();
    let spot = spots()[RIVER_BOT];
    s.spawn_rune(RuneKind::Arcane, spot);
    let courier = s.courier(rad).unwrap();
    s.unit(courier).at(spot);
    s.hero(dire).at(spot);
    s.advance(100.ms());
    let rune_id = s.view_of(rad).rune_of_kind(RuneKind::Arcane).unwrap().id;
    s.unit(courier)
        .try_order(Order::Take {
            target: dotaoss_proto::TakeTarget(rune_id),
        })
        .expect_rejected(RejectReason::WrongTargetKind);
}

#[test]
fn an_attack_order_destroys_a_rune_for_neither_a_last_hit_nor_a_deny() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Haste, spot);
    s.hero(rad).at(spot + pt(-500, 0));
    s.advance(100.ms());
    let rune_id = s.view_of(rad).rune_of_kind(RuneKind::Haste).unwrap().id;
    let ev = s.measure(rad, |s| {
        s.hero(rad).attack(Target::Unit(rune_id));
        wait_no_runes(s, 6.0, "rune destroyed by attack");
    });
    assert!(ev.all().any(|e| matches!(
        e.kind,
        EventKind::RuneDenied {
            kind: RuneKind::Haste,
            ..
        }
    )));
    s.expect_no_effect(rad, EffectId::RUNE_HASTE);
    let cs = s.player(rad).creep_score().unwrap();
    assert_eq!((cs.last_hits, cs.denies), (0, 0));
}

#[test]
fn a_fogged_rune_is_not_told_to_the_side_that_cannot_see_it() {
    let (mut s, [rad, dire]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Shield, spot);
    s.advance(100.ms());
    assert!(
        s.view_of(rad).as_view().runes.is_empty() && s.view_of(dire).as_view().runes.is_empty()
    );
    assert_eq!(full_runes(&s).len(), 1);

    s.hero(dire).at(spot + pt(700, 0));
    s.advance(100.ms());
    assert_eq!(s.view_of(dire).as_view().runes.len(), 1);
    assert!(s.view_of(rad).as_view().runes.is_empty());
}

#[test]
fn a_water_rune_mends_forty_health_and_eighty_mana_at_once() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.hero(rad).at(spot).set_pools(50, 50);
    let rad_id = s.view(rad).id;
    let ev = s.measure(rad, |s| take_spawned_rune(s, rad, RuneKind::Water, spot));
    let mended: Vec<_> = ev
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
    assert_eq!(mended, [(40, 80)]);
}

#[test]
fn a_bounty_rune_pays_every_hero_of_the_side_that_takes_it_and_nobody_else() {
    let (mut s, [r0, r1, d0]) = rune_world_opts(
        RulePreset::Default,
        false,
        RuneSet::ALL,
        [
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
    );
    cross_minute(&mut s, 8);
    let jungle = spots()[RADIANT_JUNGLE];
    assert_eq!(
        runes_near(&s, jungle).into_iter().map(|r| r.gold).max(),
        Some(Some(52))
    );

    s.hero(r0).at(jungle).apply_modifier(
        r0,
        ModifierSpec {
            gold_income: 20_000,
            ..ModifierSpec::NOMINAL
        },
        30.s(),
    );

    let g0 = [
        s.player(r0).gold(),
        s.player(r1).gold(),
        s.player(d0).gold(),
    ];
    let nw0 = [
        s.player(r0).current_net_worth().unwrap(),
        s.player(r1).current_net_worth().unwrap(),
        s.player(d0).current_net_worth().unwrap(),
    ];
    let unrel0 = [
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
        .unwrap()
        .id;
    s.hero(r0).take(Target::Unit(rune_id));
    s.wait_until(1.s(), "8:00 bounty taken", |s| {
        !s.view_of(r0)
            .as_view()
            .runes
            .iter()
            .any(|r| r.id == rune_id)
    });

    let paid = [
        s.player(r0).gold() - g0[0],
        s.player(r1).gold() - g0[1],
        s.player(d0).gold() - g0[2],
    ];
    assert_eq!((paid[0] - paid[2], paid[1] - paid[2]), (52, 52));
    assert_eq!(
        [
            s.player(r0).unreliable_gold(),
            s.player(r1).unreliable_gold(),
            s.player(d0).unreliable_gold()
        ],
        unrel0
    );
    assert_eq!(
        (s.player(r0).current_net_worth().unwrap() - nw0[0])
            - (s.player(d0).current_net_worth().unwrap() - nw0[2]),
        52
    );
}

#[test]
fn a_haste_rune_sets_the_speed_to_550_for_22_seconds_and_nothing_slows_below_it() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Haste);
    let spot = s.view(rad).pos;
    assert_eq!(s.view(rad).move_speed.to_int(), 550);
    s.hero(dire)
        .at(spot + pt(300, 0))
        .hold()
        .item("item_diffusal_blade");
    s.hero(dire)
        .use_item_on("item_diffusal_blade", rad)
        .until_cast_within(2.s());
    s.advance(100.ms());
    assert_eq!(s.view(rad).move_speed.to_int(), 550);
    s.hero(dire).at(spots()[DIRE_JUNGLE]);
    s.wait_for_effect_end(rad, EffectId::RUNE_HASTE, 23.s());
    assert_eq!(s.view(rad).move_speed.to_int(), 305);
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
    s.hero(dire).at(spot + pt(180, 0)).invulnerable(false);
    let base_dmg = s.view(rad).attack_damage;

    let base_spell = s
        .measure(rad, |s| {
            s.hero(rad)
                .cast(AbilityId::RAZE_NEAR)
                .until_cast_within(2.s());
        })
        .damaged(dire)
        .total();
    assert!(base_spell > 0);

    s.hero(rad).refresh_hero(true, true);
    s.hero(dire).refresh_hero(true, true).clear_modifiers(dire);
    take_spawned_rune(&mut s, rad, RuneKind::AmplifyDamage, spot);
    s.wait_for_effect(rad, EffectId::RUNE_AMPLIFY_DAMAGE, 1.s());
    // +80% of the base damage; the shown base is rounded, so the true one is within half a point.
    let amped = s.view(rad).attack_damage;
    assert!(((base_dmg * 18 - 9) / 10..=(base_dmg * 18 + 9 + 9) / 10).contains(&amped));

    let amped = s
        .measure(rad, |s| {
            s.hero(rad)
                .cast(AbilityId::RAZE_NEAR)
                .until_cast_within(2.s());
        })
        .damaged(dire)
        .total();
    assert!(amped > base_spell + base_spell * 12 / 100);

    s.wait_for_effect_end(rad, EffectId::RUNE_AMPLIFY_DAMAGE, 46.s());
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
        .mana_cost()
        .unwrap();
    assert_eq!(base_cost, 75);

    take_spawned_rune(&mut s, rad, RuneKind::Arcane, spot);
    s.wait_for_effect(rad, EffectId::RUNE_ARCANE, 1.s());
    assert_eq!(
        s.view(rad).ability(AbilityId::RAZE_NEAR).mana_cost(),
        Some(52)
    );

    s.hero(rad)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(2.s());
    s.advance(6.s());
    assert!(!s.view(rad).ability_ready(AbilityId::RAZE_NEAR));
    s.advance(1.2.s());
    assert!(s.view(rad).ability_ready(AbilityId::RAZE_NEAR));

    s.wait_for_effect_end(rad, EffectId::RUNE_ARCANE, 45.s());
    assert_eq!(
        s.view(rad).ability(AbilityId::RAZE_NEAR).mana_cost(),
        Some(base_cost)
    );
}

#[test]
fn a_regeneration_rune_mends_six_percent_a_second_damped_to_one_by_a_hero_and_ends_when_full() {
    let spot = spots()[RIVER_TOP];
    let (mut s, [rad, dire]) = rune_world([
        Seat::rad(HeroId::SHADOW_FIEND).at(spot).pools(25, 25),
        Seat::dire(HeroId::SHADOW_FIEND).item("item_dagon"),
    ]);
    let (max_hp, max_mana) = (s.view(rad).max_hp, s.view(rad).max_mana);

    take_spawned_rune(&mut s, rad, RuneKind::Regeneration, spot);
    s.wait_for_effect(rad, EffectId::RUNE_REGENERATION, 1.s());
    assert_eq!(
        s.view(rad).effect_stacks(EffectId::RUNE_REGENERATION),
        Some(6)
    );

    let (hp0, mana0) = (s.view(rad).hp, s.view(rad).mana);
    s.advance(1.s());
    assert!(
        s.view(rad).hp - hp0 >= max_hp * 5 / 100 && s.view(rad).mana - mana0 >= max_mana * 5 / 100
    );

    s.hero(rad).set_pools(70, 25);
    s.hero(dire)
        .at(spot + pt(250, 0))
        .use_item_on("item_dagon", rad)
        .until_damage_on_within(rad, 2.s());
    s.hero(dire).at(spots()[DIRE_JUNGLE]);
    assert_eq!(
        s.view(rad).effect_stacks(EffectId::RUNE_REGENERATION),
        Some(1)
    );
    let (hp1, mana1) = (s.view(rad).hp, s.view(rad).mana);
    s.advance(1.s());
    assert!(
        s.view(rad).hp - hp1 <= max_hp / 100 + 8 && s.view(rad).mana - mana1 <= max_mana / 100 + 8
    );

    s.advance(2.5.s());
    assert_eq!(
        s.view(rad).effect_stacks(EffectId::RUNE_REGENERATION),
        Some(6)
    );
    s.hero(rad).set_pools(25, 25);
    let hp2 = s.view(rad).hp;
    s.advance(1.s());
    assert!(s.view(rad).hp - hp2 >= max_hp * 5 / 100);

    s.hero(rad).refresh_hero(false, true);
    s.wait_for_effect_end(rad, EffectId::RUNE_REGENERATION, 1.s());
}

#[test]
fn a_creep_or_a_tower_does_not_damp_a_regeneration_rune() {
    let spot = spots()[RIVER_TOP];
    let (mut s, [rad, _]) = rune_world([
        Seat::rad(HeroId::SHADOW_FIEND).at(spot).pools(25, 25),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]);
    let max_hp = s.view(rad).max_hp;
    take_spawned_rune(&mut s, rad, RuneKind::Regeneration, spot);
    s.wait_for_effect(rad, EffectId::RUNE_REGENERATION, 1.s());

    s.create_creeps(rad, true, spot + pt(120, 0));
    let mark = s.checkpoint();
    s.wait_until(4.s(), "enemy creep hits hero", |s| {
        s.events_for(rad).since(mark).damaged(rad).any()
    });
    assert_eq!(
        s.view(rad).effect_stacks(EffectId::RUNE_REGENERATION),
        Some(6)
    );
    s.kill_creeps(CreepSide::Dire);
    s.hero(rad).set_pools(25, 25);
    let hp0 = s.view(rad).hp;
    s.advance(1.s());
    assert!(s.view(rad).hp - hp0 >= max_hp * 5 / 100);
}

#[test]
fn an_invisibility_rune_fades_the_hero_from_the_other_side_after_two_seconds_until_it_attacks() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Invisibility);
    let at = s.view(rad).pos;
    s.hero(dire).at(at + pt(300, 0)).hold();
    s.advance(1.s());
    assert!(s.entity_of(dire, rad).is_some());
    s.advance(1.5.s());
    assert!(s.entity_of(dire, rad).is_none());
    s.expect_status(rad, StatusFlags::INVISIBLE);

    s.create_creeps(rad, true, at + pt(150, 0));
    let creep = s
        .view_of(rad)
        .units()
        .find(|u| {
            u.team == Team::Dire && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
        })
        .unwrap()
        .id;
    s.hero(rad).attack(Target::Unit(creep));
    s.wait_for_effect_end(rad, EffectId::RUNE_INVISIBILITY, 4.s());
    s.advance(100.ms());
    assert!(s.entity_of(dire, rad).is_some());
}

#[test]
fn an_invisibility_rune_disguise_defeats_true_sight_until_an_enemy_tower_approaches() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Invisibility);
    let at = s.view(rad).pos;
    s.hero(rad).stop();
    s.hero(dire).at(at + pt(120, 0));
    plant_sentry_and_obs(&mut s, dire, at);
    s.hero(dire).at(spots()[DIRE_JUNGLE]);
    assert!(s.entity_of(dire, rad).is_some());
    let speed = s.view(rad).move_speed;
    s.wait_for_effect(rad, EffectId::RUNE_DISGUISE, 3.s());
    assert!(
        s.view(rad)
            .effect_remaining(EffectId::RUNE_DISGUISE)
            .is_some()
    );
    assert_eq!(s.view(rad).move_speed, speed);
    assert!(s.entity_of(dire, rad).is_none());

    let tower_pos = dire_unit_pos(&s, dire, UnitKind::Tower);
    s.hero(rad).at(tower_pos + pt(-700, 0));
    s.wait_for_effect_end(rad, EffectId::RUNE_DISGUISE, 1.s());
    s.expect_effect(rad, EffectId::RUNE_INVISIBILITY);
    assert!(s.entity_of(dire, rad).is_some());

    s.hero(rad).at(at);
    s.advance(200.ms());
    s.expect_no_effect(rad, EffectId::RUNE_DISGUISE);
    assert!(s.entity_of(dire, rad).is_some());
}

#[test]
fn enemy_tower_prevents_invisibility_disguise_at_fade() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Invisibility);
    let tower_pos = dire_unit_pos(&s, dire, UnitKind::Tower);
    s.hero(rad).at(tower_pos + pt(-800, 0));
    s.advance(2.5.s());
    s.expect_no_effect(rad, EffectId::RUNE_DISGUISE);
}

#[test]
fn enemy_fountain_prevents_invisibility_disguise_at_fade() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Invisibility);
    let fountain_pos = dire_unit_pos(&s, dire, UnitKind::Fountain);
    s.hero(dire).at(spots()[RADIANT_JUNGLE]);
    s.hero(rad)
        .invulnerable(true)
        .at(fountain_pos + pt(-850, 0));
    s.advance(2.5.s());
    s.expect_no_effect(rad, EffectId::RUNE_DISGUISE);
}

#[test]
fn enemy_barracks_alone_does_not_prevent_invisibility_disguise_at_fade() {
    let (mut s, [rad, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .rule(|r| {
            r.runes = RuneSet::ALL;
            r.objectives = ObjectiveSet::NONE;
        })
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND).at(spots()[RADIANT_JUNGLE]),
        ])
        .build();
    let rax_pos = dire_unit_pos(&s, rad, UnitKind::Barracks);
    let nearby_towers: Vec<EntityId> = s
        .view_of(rad)
        .units()
        .filter(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::Tower
                && u.pos.within(rax_pos, rules::units(1500))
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
    s.wait_for_effect(rad, EffectId::RUNE_INVISIBILITY, 1.s());
    s.hero(rad).at(rax_pos + pt(-500, -500));
    s.advance(2.5.s());
    s.expect_effect(rad, EffectId::RUNE_DISGUISE);
}

#[test]
fn disguise_ends_at_the_first_runes_expiry_even_if_a_second_rune_is_active() {
    for take_second in [false, true] {
        let (mut s, [rad, _]) = setup_and_take_rune(RuneKind::Invisibility);
        let spot = spots()[RIVER_TOP];
        s.wait_for_effect(rad, EffectId::RUNE_DISGUISE, 3.s());
        let first_started = s.game_time() - 2.s();
        if take_second {
            s.advance(5.s());
            take_spawned_rune(&mut s, rad, RuneKind::Invisibility, spot);
        }
        let to_44s = 44.s().saturating_sub(s.game_time() - first_started);
        if !to_44s.is_zero() {
            s.advance(to_44s);
        }
        s.expect_effect(rad, EffectId::RUNE_DISGUISE);
        s.advance(2.s());
        s.expect_no_effect(rad, EffectId::RUNE_DISGUISE);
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
    s.hero(dire).at(at + pt(120, 0));
    plant_sentry_and_obs(&mut s, dire, at);
    s.hero(dire).at(spots()[DIRE_JUNGLE]);
    s.wait_for_effect(rad, EffectId::RUNE_DISGUISE, 3.s());

    s.hero(rad)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(2.s());
    s.advance(200.ms());
    s.expect_no_effect(rad, EffectId::RUNE_INVISIBILITY);
    s.expect_effect(rad, EffectId::RUNE_DISGUISE);
    assert!(s.entity_of(dire, rad).is_none());

    s.create_creeps(rad, true, at + pt(150, 0));
    let creep = s
        .view_of(rad)
        .units()
        .find(|u| {
            u.team == Team::Dire && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
        })
        .unwrap()
        .id;
    s.hero(rad).attack(Target::Unit(creep));
    s.wait_for_effect_end(rad, EffectId::RUNE_DISGUISE, 4.s());
    s.advance(100.ms());
    assert!(s.entity_of(dire, rad).is_some());
}

#[test]
fn an_enemy_hero_at_fade_prevents_disguise_for_the_life_of_the_rune() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Invisibility);
    let at = s.view(rad).pos;
    s.hero(rad).stop();
    s.hero(dire).at(at + pt(300, 0)).hold();
    plant_sentry_and_obs(&mut s, dire, at);
    s.advance(2.5.s());
    s.expect_no_effect(rad, EffectId::RUNE_DISGUISE);
    assert!(s.entity_of(dire, rad).is_some());

    s.hero(dire).at(at + pt(1550, 0));
    s.advance(300.ms());
    s.expect_no_effect(rad, EffectId::RUNE_DISGUISE);
    assert!(s.entity_of(dire, rad).is_some());
}

#[test]
fn a_cast_breaks_an_invisibility_rune() {
    let (mut s, [rad, _]) = setup_and_take_rune(RuneKind::Invisibility);
    s.hero(rad)
        .level(7)
        .learn(AbilityId::RAZE_NEAR, 1)
        .refresh_hero(true, true);
    s.advance(3.s());
    s.expect_effect(rad, EffectId::RUNE_INVISIBILITY);
    s.hero(rad)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(2.s());
    s.wait_for_effect_end(rad, EffectId::RUNE_INVISIBILITY, 1.s());
}

#[test]
fn a_shield_rune_takes_half_the_maximum_health_of_every_kind_of_damage_before_health() {
    let (mut s, [rad, _]) = setup_and_take_rune(RuneKind::Shield);
    let (barrier, before) = (s.view(rad).max_hp * 50 / 100, s.view(rad).hp);
    let half = (barrier / 2) as u16;
    s.hero(rad).damage(half, DamageKind::Pure);
    assert_eq!(s.view(rad).hp, before);
    assert_eq!(
        s.view(rad).effect_stacks(EffectId::RUNE_SHIELD).unwrap() as i32,
        barrier - i32::from(half)
    );

    s.hero(rad).damage(barrier as u16, DamageKind::Physical);
    assert!(s.view(rad).hp < before);
    s.expect_no_effect(rad, EffectId::RUNE_SHIELD);
}

#[test]
fn a_shield_rune_runs_out_after_seventy_five_seconds() {
    let (mut s, [rad, _]) = setup_and_take_rune(RuneKind::Shield);
    s.advance(74.s());
    s.expect_effect(rad, EffectId::RUNE_SHIELD);
    s.wait_for_effect_end(rad, EffectId::RUNE_SHIELD, 2.s());
}

#[test]
fn an_illusion_rune_makes_two_illusions_that_deal_35_percent_and_take_300_percent() {
    let (mut s, [rad, dire]) = setup_and_take_rune(RuneKind::Illusion);
    let hero_pos = s.view(rad).pos;
    let made: Vec<EntityId> = sf_illusions(&s, rad).into_iter().collect();
    assert_eq!(made.len(), 2);
    for &ill in &made {
        let u = s.view_of(rad).unit(ill).unwrap();
        assert_eq!((u.team, u.is_illusion), (Team::Radiant, true));
        assert_ne!(u.pos, hero_pos);
    }

    let hp0 = s.view_of(rad).unit(made[0]).unwrap().hp;
    s.hero(rad)
        .damage_on(Target::Unit(made[0]), 100, DamageKind::Pure);
    assert_eq!(hp0 - s.view_of(rad).unit(made[0]).unwrap().hp, 300);

    let ill_pos = s.view_of(rad).unit(made[1]).unwrap().pos;
    s.hero(dire)
        .at(ill_pos + pt(150, 0))
        .hold()
        .refresh_hero(true, true);
    let dire_id = s.entity_of(rad, dire).unwrap();
    let ill_h = s.unit_handle(rad, made[1]);
    let ill_hit = s
        .unit(ill_h)
        .attack(Target::Unit(dire_id))
        .capture_hit()
        .amounts_on(dire)[0];
    s.unit(ill_h).stop();

    s.hero(dire).refresh_hero(true, true);
    let hero_hit = s
        .hero(rad)
        .attack(Target::Unit(dire_id))
        .capture_hit()
        .amounts_on(dire)[0];
    s.hero(rad).stop();
    // The two rolls are independent. Apply the 35% illusion multiplier
    // before physical mitigation and round each attack packet up.
    let v = s.view(rad);
    let hit = |raw, percent| {
        dotaoss_core::Damage::whole(raw)
            .percent(percent)
            .mitigate(DamageKind::Physical, s.view(dire).armor, 0)
            .ceil()
    };
    for (amount, pct) in [(hero_hit, 100), (ill_hit, 35)] {
        assert!((hit(v.attack_damage_min, pct)..=hit(v.attack_damage_max, pct)).contains(&amount));
    }

    s.hero(rad).level(1).learn(AbilityId::RAZE_NEAR, 1);
    s.unit(ill_h)
        .try_order(Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::None,
        })
        .expect_rejected(RejectReason::NotCastable);
    assert!(s.view_of(dire).as_view().players[0].unit.is_none());

    s.hero(dire).at(spots()[DIRE_JUNGLE]);
    s.wait_until(76.s(), "illusions expire after 75s", |s| {
        sf_illusions(s, rad).is_empty()
    });
}

#[test]
fn a_second_illusion_rune_replaces_the_first_pair() {
    let (mut s, [rad, _]) = setup_and_take_rune(RuneKind::Illusion);
    let first = sf_illusions(&s, rad);
    assert_eq!(first.len(), 2);

    take_spawned_rune(&mut s, rad, RuneKind::Illusion, spots()[RIVER_TOP]);
    let second = sf_illusions(&s, rad);
    assert_eq!(second.len(), 2);
    assert!(first.is_disjoint(&second));
}

#[test]
fn a_rune_does_not_spawn_when_the_match_does_not_ask_for_its_kind() {
    let (mut s, _) = rune_world_opts(
        RulePreset::Default,
        false,
        RuneSet::of(RuneKind::Water),
        [
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
    );
    assert!(cross_minute(&mut s, 0).is_empty());
    assert_eq!(cross_minute(&mut s, 2).len(), 2);
    assert!(cross_minute(&mut s, 6).is_empty());
}

#[test]
fn a_cheat_puts_a_rune_at_the_spot_nearest_the_cursor_as_the_schedule_does() {
    let jungle = spots()[RADIANT_JUNGLE];
    let near = jungle + pt(900, -300);
    let cheat_order = |kind| Cheat::SpawnRune { kind, at: near };
    let allowed = RuneSet::of(RuneKind::Haste).with(RuneKind::Bounty);

    let (mut s, [rad, _]) = rune_world_opts(
        RulePreset::Default,
        false,
        allowed,
        [
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
    );
    let before: BTreeSet<EntityId> = full_runes(&s).into_iter().map(|r| r.id).collect();
    s.hero(rad)
        .try_cheat(cheat_order(RuneKind::Haste))
        .expect_accepted();
    let spawned: Vec<_> = full_runes(&s)
        .into_iter()
        .filter(|r| !before.contains(&r.id))
        .map(|r| (r.kind, r.pos))
        .collect();
    assert_eq!(spawned, [(RuneKind::Haste, jungle)]);
    assert_eq!(full_runes(&s).len(), 1);

    s.hero(rad)
        .try_cheat(cheat_order(RuneKind::Bounty))
        .expect_accepted();
    let worth: Vec<_> = full_runes(&s)
        .iter()
        .filter(|r| r.kind == RuneKind::Bounty)
        .map(|r| r.gold)
        .collect();
    assert_eq!(worth, [Some(40)]);
    s.hero(rad)
        .try_cheat(cheat_order(RuneKind::Shield))
        .expect_rejected(RejectReason::BadCheat);

    let (mut plain, [rad2, _]) = TestServer::builder()
        .map(DOTA_ID)
        .cheats(false)
        .rule(move |r| {
            r.objectives = ObjectiveSet::NONE;
            r.runes = allowed;
        })
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    plain
        .hero(rad2)
        .try_cheat(cheat_order(RuneKind::Haste))
        .expect_rejected(RejectReason::NoCheats);
}

#[test]
fn a_cheat_rune_is_refused_on_a_map_without_rune_spots() {
    let (mut s, [rad, _]) = TestServer::builder()
        .map(MapId(1))
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.hero(rad)
        .try_cheat(Cheat::SpawnRune {
            kind: RuneKind::Haste,
            at: pt(9000, 9000),
        })
        .expect_rejected(RejectReason::BadCheat);
}

#[test]
fn a_seat_that_names_a_rune_as_its_view_does_takes_it() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Haste, spot);
    s.hero(rad).at(spot + pt(-500, 0));
    s.advance(100.ms());
    let seat_name = s.view_of(rad).rune_of_kind(RuneKind::Haste).unwrap().id;
    let spec_name = s.full_view().rune_of_kind(RuneKind::Haste).unwrap().id;
    assert_ne!(seat_name, spec_name);

    let start = s.game_time();
    s.hero(rad).take(Target::Unit(seat_name));
    s.wait_for_effect(rad, EffectId::RUNE_HASTE, 5.s());
    assert!(s.game_time() - start > 700.ms());
}

#[test]
fn a_seat_that_walks_over_a_rune_does_not_take_it() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Haste, spot);
    s.hero(rad).at(spot + pt(-500, 0));
    s.advance(100.ms());
    s.hero(rad)
        .move_to(spot + pt(500, 0))
        .until_arrived_within(6.s());
    assert_eq!(full_runes(&s).len(), 1);
    s.expect_no_effect(rad, EffectId::RUNE_HASTE);
}

#[test]
fn a_seat_that_names_a_rune_as_its_view_does_destroys_it_by_an_attack_order() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Haste, spot);
    s.hero(rad).at(spot + pt(-500, 0));
    s.advance(100.ms());
    let seat_name = s.view_of(rad).rune_of_kind(RuneKind::Haste).unwrap().id;
    s.hero(rad).attack(Target::Unit(seat_name));
    wait_no_runes(&mut s, 5.0, "attack destroys rune");
    s.expect_no_effect(rad, EffectId::RUNE_HASTE);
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
        assert_eq!(
            stacked.iter().map(|r| r.gold).collect::<Vec<_>>(),
            [Some(40), Some(46), Some(52), Some(58)]
        );
        let pos: Vec<Vec2> = stacked.iter().map(|r| r.pos).collect();
        assert_eq!(pos[0], origin);
        assert!(pos[1..].iter().all(|&p| about(origin, p, 90)) && spaced(&pos));
    }
}

#[test]
fn at_every_spawner_of_the_map_a_second_rune_lies_ninety_units_from_the_first() {
    for origin in spots() {
        let (mut s, _) = rune_duel();
        s.spawn_rune(RuneKind::Bounty, origin);
        s.spawn_rune(RuneKind::Bounty, origin);
        let stacked = runes_near(&s, origin);
        assert_eq!(stacked.len(), 2);
        assert_eq!(stacked.iter().filter(|r| r.pos == origin).count(), 1);
        assert_eq!(
            stacked.iter().filter(|r| about(origin, r.pos, 90)).count(),
            1
        );
    }
}

#[test]
fn a_third_and_a_fourth_stack_keep_the_ring_and_the_spacing() {
    let (mut s, _) = rune_duel();
    let origin = spots()[RADIANT_JUNGLE];
    for _ in 0..4 {
        s.spawn_rune(RuneKind::Bounty, origin);
    }
    let pos: Vec<Vec2> = runes_near(&s, origin).iter().map(|r| r.pos).collect();
    assert_eq!(pos.len(), 4);
    assert_eq!(pos.iter().filter(|&&p| p == origin).count(), 1);
    assert_eq!(pos.iter().filter(|&&p| about(origin, p, 90)).count(), 3);
    assert!(spaced(&pos));
}

#[test]
fn the_ring_is_turned_by_a_draw_that_the_match_repeats_and_that_differs_between_moments() {
    let second_pos = |wait_ms: u64| {
        let (mut s, _) = rune_duel();
        let origin = spots()[RADIANT_JUNGLE];
        s.spawn_rune(RuneKind::Bounty, origin);
        s.advance(wait_ms.ms());
        s.spawn_rune(RuneKind::Bounty, origin);
        runes_near(&s, origin)
            .into_iter()
            .find(|r| r.pos != origin)
            .unwrap()
            .pos
    };
    assert_eq!(second_pos(200), second_pos(200));
    let places: BTreeSet<Vec2> = (1..=12).map(|k| second_pos(k * 100)).collect();
    assert!(places.len() >= 6);
}

#[test]
fn a_rune_taken_from_the_spawner_frees_it_for_the_next_spawn() {
    let (mut s, [rad, _]) = rune_duel();
    let origin = spots()[RADIANT_JUNGLE];
    s.spawn_rune(RuneKind::Bounty, origin);
    s.spawn_rune(RuneKind::Bounty, origin);
    s.hero(rad).at(origin);
    let on_origin = s
        .view_of(rad)
        .as_view()
        .runes
        .iter()
        .find(|r| r.pos == origin)
        .unwrap()
        .id;
    s.hero(rad).take(Target::Unit(on_origin));
    s.wait_until(1.s(), "first bounty taken", |s| {
        runes_near(s, origin).len() == 1
    });

    s.spawn_rune(RuneKind::Bounty, origin);
    let pos: Vec<Vec2> = runes_near(&s, origin).iter().map(|r| r.pos).collect();
    assert_eq!(pos.len(), 2);
    assert!(pos.contains(&origin));
}

#[test]
fn a_stunned_hero_in_reach_takes_the_rune_only_when_the_stun_lifts() {
    let (mut s, [rad, _]) = rune_duel();
    let spot = spots()[RIVER_TOP];
    s.spawn_rune(RuneKind::Haste, spot);
    s.hero(rad).at(spot);
    let rune_id = s.view_of(rad).rune_of_kind(RuneKind::Haste).unwrap().id;
    s.hero(rad).stun(rad, 1.5.s()).take(Target::Unit(rune_id));
    s.advance(1.s());
    assert_eq!(full_runes(&s).len(), 1);
    wait_no_runes(&mut s, 1.5, "order executes once stun lifts");
    s.expect_effect(rad, EffectId::RUNE_HASTE);
}

#[test]
fn spawners_placing_runes_on_one_tick_draw_different_phases() {
    let (mut s, _) = rune_duel();
    cross_minute(&mut s, 0);
    cross_minute(&mut s, 4);
    let offset_at = |spot: usize| {
        let origin = spots()[spot];
        runes_near(&s, origin)
            .into_iter()
            .find(|r| r.pos != origin)
            .unwrap()
            .pos
            - origin
    };
    assert_ne!(offset_at(DIRE_JUNGLE), offset_at(RADIANT_JUNGLE));
}

#[test]
fn illusion_rune_replaces_its_family_and_snapshots_the_heros_current_pools() {
    let (mut s, [rad, _]) = setup_and_take_rune(RuneKind::Illusion);
    let old_runes = sf_illusions(&s, rad);
    assert_eq!(old_runes.len(), 2);

    let manta_pair: BTreeSet<EntityId> = s
        .spawn_manta_illusions(rad)
        .into_iter()
        .map(|u| u.id())
        .collect();
    assert_eq!(manta_pair.len(), 2);

    let spot = spots()[RIVER_TOP];
    s.hero(rad).at(spot).set_pools(30, 40);
    let (exp_hp, exp_mana) = (s.view(rad).hp, s.view(rad).mana);
    take_spawned_rune(&mut s, rad, RuneKind::Illusion, spot);

    let current = sf_illusions(&s, rad);
    assert!(manta_pair.iter().all(|id| current.contains(id)));
    assert!(old_runes.iter().all(|id| !current.contains(id)));
    let created: Vec<EntityId> = current.difference(&manta_pair).copied().collect();
    assert_eq!(created.len(), 2);
    for ill in created {
        let u = s.view_of(rad).unit(ill).unwrap();
        // Copied from the hero's pools, which regenerate up to one point in the tick the rune takes.
        assert!(
            (exp_hp..=exp_hp + 1).contains(&u.hp) && (exp_mana..=exp_mana + 1).contains(&u.mana)
        );
    }
}

#[test]
fn amplify_damage_rune_amplifies_physical_quill_spray() {
    let (mut s, [bb, sven]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(7)
            .learn(AbilityId::QUILL_SPRAY, 4),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST).item(ItemId::HEART),
    ])
    .build();
    s.start_game();
    let quill_hit = |s: &mut TestServer| {
        s.measure(bb, |s| {
            s.hero(bb).cast(AbilityId::QUILL_SPRAY);
            s.advance(300.ms());
        })
        .damaged(sven)
        .amounts()[0]
    };
    let base_quill = quill_hit(&mut s);
    s.advance(16.s());
    s.grant_rune(bb, RuneKind::AmplifyDamage);
    s.hero(bb).refresh();
    let amp_quill = quill_hit(&mut s);
    assert!(amp_quill > base_quill, "{base_quill} -> {amp_quill}");
}

#[test]
fn regeneration_rune_damped_by_enemy_summon_damage() {
    let (mut s, [axe, lycan]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(10),
        Seat::dire(HeroId::LYCAN).east(470).level(7).max_abilities(),
    ])
    .build();
    s.start_game();
    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES);
    let wolf = s.wait_spawn(lycan, "Dire Lycan Wolf", |u| {
        u.kind == UnitKind::Summon && u.team == Team::Dire
    });
    s.hero(lycan).damage_on(axe, 600, DamageKind::Pure);
    s.grant_rune(axe, RuneKind::Regeneration);
    s.wait_until(2.s(), "Regen rune active", |s| {
        s.view(axe).hp_regen > Fixed::from_int(40)
    });
    let regen0 = s.view(axe).hp_regen;
    s.unit(wolf).attack(axe);
    s.wait_until(3.s(), "Wolf hit damps Regeneration Rune", |s| {
        s.view(axe).hp_regen < regen0 / Fixed::from_int(2)
    });
}

#[test]
fn illusion_rune_disjoints_incoming_projectiles() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_bottle"),
        Seat::dire(HeroId::SVEN)
            .east(550)
            .learn(AbilityId::STORM_BOLT, 1),
    ])
    .passive()
    .build();

    s.hero(axe).demo_rune(RuneKind::Illusion);
    let rune_id = s.view_of(axe).runes.first().unwrap().id;
    s.hero(axe).take(rune_id);
    s.wait_until(2.s(), "Axe bottles Illusion Rune", |s| {
        s.view(axe)
            .items
            .iter()
            .flatten()
            .any(|it| it.rune.is_some())
    });
    s.hero(axe).at(ARENA_WEST).hold();
    s.hero(sven).at(ARENA_WEST + pt(550, 0)).hold();

    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, axe)
        .until_cast();
    s.wait_until(1.s(), "Storm Hammer projectile in flight", |s| {
        s.view_of(axe)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::STORM_BOLT)))
    });

    let ev = s.measure(axe, |s| {
        s.hero(axe).use_item("item_bottle").until_cast();
        s.advance(2.s());
    });
    ev.damaged(axe)
        .by(Inflictor::Ability(AbilityId::STORM_BOLT))
        .assert_none();
}

#[test]
fn ranged_rune_deny_winds_up_fires_projectile_and_cancel_mid_windup_spares_rune() {
    // Live Dota 7.42a build 7029: Lina (0.75s attack point, 1000 u/s missile) attacking a rune
    // 400u away while facing the opposite direction turns, winds up (Stop at 0.25s spares the
    // rune), launches a projectile at attack point (~0.85s: rune still intact in flight even if
    // Lina stops), and destroys the rune on projectile impact (~1.17s).
    let rune_pos = spots()[RIVER_TOP];
    let lina_pos = rune_pos + pt(-280, 280);
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).at(lina_pos),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .passive()
    .build();

    s.hero(lina).face_toward(lina_pos + pt(-280, 280));
    let rune = s.spawn_rune_at(lina, RuneKind::Haste, rune_pos);
    s.advance(100.ms());
    s.observe_rune_exists(lina, rune).assert_true();

    // Start ranged deny attack, then cancel mid-windup -> rune must survive.
    s.hero(lina).attack(Target::Unit(rune));
    s.advance(250.ms());
    s.observe_rune_exists(lina, rune).assert_true();
    s.hero(lina).stop();
    s.advance(1.s());
    s.observe_rune_exists(lina, rune).assert_true();

    // Attack again: after attack point (~0.85s) projectile is mid-flight over ~396u; stopping
    // Lina after launch still lets the projectile finish and destroy the rune on impact.
    s.hero(lina).attack(Target::Unit(rune));
    s.advance(900.ms());
    s.observe_rune_exists(lina, rune).assert_true();
    s.hero(lina).stop();
    s.wait_rune_gone(lina, rune, 2.s());
    s.observe_rune_exists(lina, rune).assert_false();
}

#[test]
fn melee_rune_deny_turns_winds_up_and_cancel_mid_windup_spares_rune() {
    // Earthshaker has a long 0.467s melee attack point: facing away and cancelling mid-windup
    // spares the rune, while completing the swing destroys it.
    let rune_pos = spots()[RIVER_TOP];
    let es_pos = rune_pos + pt(-70, 70);
    let (mut s, [es, _]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).at(es_pos),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .passive()
    .build();

    s.hero(es).face_toward(es_pos + pt(-200, 200));
    let rune = s.spawn_rune_at(es, RuneKind::Haste, rune_pos);
    s.advance(100.ms());

    s.hero(es).attack(Target::Unit(rune));
    s.advance(200.ms());
    s.observe_rune_exists(es, rune).assert_true();
    s.hero(es).stop();
    s.advance(1.s());
    s.observe_rune_exists(es, rune).assert_true();

    s.hero(es).attack(Target::Unit(rune));
    s.wait_rune_gone(es, rune, 2.s());
    s.observe_rune_exists(es, rune).assert_false();
}

#[test]
fn illusions_and_player_summons_can_deny_runes_while_couriers_cannot() {
    // Live Dota 7.42a build 7029: hero illusions, Spirit Bear, and Lycan Wolves can deny runes
    // with normal attacks, while couriers cannot.
    let rune_pos = spots()[RIVER_TOP];
    let (mut s, [sven, lycan, druid, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(7)
            .item(ItemId::MANTA)
            .at(rune_pos + pt(-350, 350)),
        Seat::rad(HeroId::LYCAN)
            .level(7)
            .learn(AbilityId::SUMMON_WOLVES, 1)
            .at(rune_pos + pt(-250, 350)),
        Seat::rad(HeroId::LONE_DRUID)
            .level(7)
            .at(rune_pos + pt(300, -300)),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .passive()
    .build();

    // 1. Hero illusion denies rune.
    s.hero(sven).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu = s.illusion(sven, 0);
    s.unit(illu).at(rune_pos + pt(-70, 70)).hold();
    let r_illu = s.spawn_rune_at(sven, RuneKind::Haste, rune_pos);
    s.advance(100.ms());
    s.unit(illu).attack(Target::Unit(r_illu));
    s.wait_rune_gone(sven, r_illu, 3.s());
    s.observe_rune_exists(sven, r_illu).assert_false();
    s.unit(illu).at(ARENA_WEST).hold();

    // 2. Lycan Wolf summon denies rune.
    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES).until_cast();
    let wolf = s.summoned(lycan, AbilityId::SUMMON_WOLVES, "npc_dota_lycan_wolf1", 0);
    s.unit(wolf).at(rune_pos + pt(-70, 70)).hold();
    let r_wolf = s.spawn_rune_at(sven, RuneKind::Haste, rune_pos);
    s.advance(100.ms());
    s.unit(wolf).attack(Target::Unit(r_wolf));
    s.wait_rune_gone(sven, r_wolf, 3.s());
    s.observe_rune_exists(sven, r_wolf).assert_false();
    s.unit(wolf).at(ARENA_WEST + pt(120, 0)).hold();

    // 3. Lone Druid Spirit Bear summon denies rune.
    s.hero(druid).cast(AbilityId::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(
        druid,
        AbilityId::SPIRIT_BEAR,
        "npc_dota_lone_druid_bear1",
        0,
    );
    s.unit(bear).at(rune_pos + pt(70, -70)).hold();
    let r_bear = s.spawn_rune_at(sven, RuneKind::Haste, rune_pos);
    s.advance(100.ms());
    s.unit(bear).attack(Target::Unit(r_bear));
    s.wait_rune_gone(sven, r_bear, 3.s());
    s.observe_rune_exists(sven, r_bear).assert_false();
    s.unit(bear).at(ARENA_WEST + pt(-240, 0)).hold();

    // 4. Courier cannot deny a rune.
    let cour = s.bind_courier(sven);
    s.unit(cour).at(rune_pos + pt(-70, 70)).hold();
    let r_cour = s.spawn_rune_at(sven, RuneKind::Haste, rune_pos);
    s.advance(100.ms());
    s.unit(cour).attack(Target::Unit(r_cour));
    s.advance(1.5.s());
    s.observe_rune_exists(sven, r_cour).assert_true();
}

#[test]
fn rune_picked_up_mid_flight_leaves_ranged_deny_projectile_harmless() {
    let rune_pos = spots()[RIVER_TOP];
    let lina_pos = rune_pos + pt(-280, 280);
    let axe_pos = rune_pos + pt(50, -50);
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).at(lina_pos),
        Seat::dire(HeroId::AXE).at(axe_pos),
    ])
    .passive()
    .build();

    s.hero(lina).face_toward(rune_pos);
    let rune = s.spawn_rune_at(lina, RuneKind::Haste, rune_pos);
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(lina).attack(Target::Unit(rune));
    // Wait until Lina launches the ranged deny projectile.
    s.wait_until(1.5.s(), "Lina launches deny projectile", |s| {
        !s.view_of(lina).projectiles.is_empty()
    });
    s.observe_rune_exists(lina, rune).assert_true();

    // Axe picks up the rune while Lina's projectile is mid-flight.
    s.hero(axe).take(Target::Unit(rune));
    s.wait_effect(axe, EffectId::RUNE_HASTE);
    s.advance(1.s());

    s.observe_damage_since(mark, axe).assert_eq(0);
    assert!(
        !s.events_for(lina)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::RuneDenied { .. })),
        "picking up a rune mid-flight must not emit RuneDenied"
    );
}

#[test]
fn arcane_rune_cast_rates_visible_to_allies_and_spectator_only() {
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::RuneKind;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [r, d]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(150),
    ])
    .with_spectator()
    .build();
    s.grant_rune(r, RuneKind::Arcane);
    s.wait_effect(r, Ef::RUNE_ARCANE);
    assert_eq!(s.view(r).cast_rates(), Some((7_500, 7_000)));
    assert_eq!(
        s.full_view().seat_hero(r).unwrap().cast_rates(),
        Some((7_500, 7_000))
    );
    assert_eq!(s.seen_hero(d, r).cast_rates(), None);
}

#[test]
#[ignore = "pv3 RED: a basic dispel takes the Invisibility rune off"]
fn invisibility_rune_stays_through_a_dispel() {
    let spot = map_of(DOTA_ID).rune_spots[0].at;
    let (mut s, [axe]) =
        TestServer::arena([Seat::rad(HeroId::AXE).level(10).at(spot + pt(-120, 120))])
            .passive()
            .build();
    let rune = s.spawn_rune_at(axe, RuneKind::Invisibility, spot);
    s.hero(axe).take(rune);
    s.advance(3.s());
    s.observe(axe)
        .has_effect(EffectId::RUNE_INVISIBILITY)
        .assert_true();
    s.hero(axe).dispel(false, true);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(EffectId::RUNE_INVISIBILITY)
        .assert_true();
}

fn rad(hero: HeroId) -> Seat {
    Seat::rad(hero).held().no_auto_attack()
}

fn dire(hero: HeroId) -> Seat {
    Seat::dire(hero).held().no_auto_attack()
}

fn spirit_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.summoned(
        druid,
        AbilityId::SPIRIT_BEAR,
        "npc_dota_lone_druid_bear1",
        0,
    )
}

/// Lays a rune at the river spot nearest `seat` and tells where it is.
fn lay_rune(s: &mut TestServer, seat: SeatHandle, kind: RuneKind) -> (EntityId, Vec2) {
    s.hero(seat).demo_rune(kind);
    s.advance(0.1.s());
    let rune = s.view_of(seat).rune_of_kind(kind).expect("the rune lies");
    (rune.id, rune.pos)
}

/// Live: 300 and then, after a second rune, 500 pure damage leave a hero of 1,220 health unhurt.
#[test]
#[ignore = "pv3 RED: a second Shield Rune leaves the worn barrier as it is"]
fn a_second_shield_rune_makes_the_barrier_whole_again() {
    let (mut s, [axe, _]) = TestServer::arena([
        rad(HeroId::AXE).level(10),
        dire(HeroId::LION).level(10).east(700),
    ])
    .build();
    for _ in 0..2 {
        let (rune, at) = lay_rune(&mut s, axe, RuneKind::Shield);
        s.hero(axe).at(at);
        s.hero(axe).take(Target::Unit(rune));
        s.advance(0.5.s());
        s.observe(axe)
            .has_effect(EffectId::RUNE_SHIELD)
            .assert_true();
        s.hero(axe).damage(400, DamageKind::Pure);
        s.advance(0.1.s());
    }
    s.observe(axe).hp.assert_eq(1220);
}

/// Live: ordered to a rune, the bear takes it and wears the haste.
#[test]
#[ignore = "pv3 RED: a Spirit Bear is refused a rune"]
fn a_spirit_bear_takes_a_rune() {
    let (mut s, [druid, _]) = TestServer::arena([
        rad(HeroId::LONE_DRUID).level(10),
        dire(HeroId::LION).level(10).east(700),
    ])
    .build();
    let bear = spirit_bear(&mut s, druid);
    let (rune, at) = lay_rune(&mut s, druid, RuneKind::Haste);
    s.unit(bear).at(at);
    s.unit(bear)
        .try_order(Order::Take {
            target: TakeTarget(rune),
        })
        .allow_rejected();
    s.advance(0.5.s());
    s.observe(bear)
        .has_effect(EffectId::RUNE_HASTE)
        .assert_true();
}
